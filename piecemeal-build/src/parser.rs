use std::convert::TryInto;
use std::num::ParseIntError;
use std::ops::RangeInclusive;
use std::str;
use std::{
    convert::TryFrom,
    path::{Path, PathBuf},
};

use crate::comments::{leading_comment, position, with_source};
use crate::errors::Error;
use crate::types::{
    Enumeration, Field, FieldType, FileDescriptor, Frequency, MAX_FIELD_NUMBER, Message, OneOf,
    Proto2Frequency, Proto3Frequency, Syntax,
};

use nom::{
    Parser,
    branch::alt,
    bytes::complete::{is_not, tag, take_till, take_until, take_while1},
    character::complete::{alpha1, alphanumeric1, anychar, char, digit1, hex_digit1, satisfy},
    combinator::{cut, map, map_res, not, opt, peek, recognize, value},
    error::{ContextError, ErrorKind, FromExternalError},
    multi::{many0, many1, separated_list1},
    number::complete::recognize_float,
    sequence::{delimited, pair, preceded, separated_pair, terminated},
};

/// The error produced by the parser.
///
/// Parsers that commit to a construct once they've seen its keyword (e.g. `message`) use [`cut`] for the rest of it,
/// so that an error inside the construct is reported where it occurs, rather than at the start of the construct.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ParseError<I> {
    /// The remaining input at the point of the error.
    input: I,
    /// A description of what was expected at that point, if known.
    expected: Option<&'static str>,
    /// A complete description of the error, which takes precedence over `expected`.
    message: Option<String>,
    /// Whether the error is due to an unsupported (but valid) feature, rather than invalid syntax.
    unsupported: bool,
}

impl<'a> ParseError<&'a str> {
    fn with_message(input: &'a str, message: impl Into<String>) -> Self {
        Self {
            input,
            expected: None,
            message: Some(message.into()),
            unsupported: false,
        }
    }

    /// Creates an error for a valid, but unsupported, feature at the start of `input`.
    fn unsupported(input: &'a str, message: impl Into<String>) -> Self {
        Self {
            unsupported: true,
            ..Self::with_message(input, message)
        }
    }

    /// Returns a score for how informative this error is, used to choose between errors at the same position.
    fn detail(&self) -> u8 {
        match (&self.message, self.expected) {
            _ if self.unsupported => 3,
            (Some(_), _) => 2,
            (None, Some(_)) => 1,
            (None, None) => 0,
        }
    }
}

impl<'a> nom::error::ParseError<&'a str> for ParseError<&'a str> {
    fn from_error_kind(input: &'a str, _kind: ErrorKind) -> Self {
        Self {
            input,
            expected: None,
            message: None,
            unsupported: false,
        }
    }

    fn append(_input: &'a str, _kind: ErrorKind, other: Self) -> Self {
        other
    }

    fn or(self, other: Self) -> Self {
        // Prefer the error from the alternative that got furthest, as it's most likely the one that was intended.
        match self.input.len().cmp(&other.input.len()) {
            std::cmp::Ordering::Less => self,
            std::cmp::Ordering::Greater => other,
            std::cmp::Ordering::Equal if self.detail() > other.detail() => self,
            std::cmp::Ordering::Equal => other,
        }
    }
}

impl<'a> ContextError<&'a str> for ParseError<&'a str> {
    fn add_context(_input: &'a str, ctx: &'static str, mut other: Self) -> Self {
        // Keep the innermost (most specific) context.
        if other.expected.is_none() {
            other.expected = Some(ctx);
        }
        other
    }
}

/// Errors from `map_res` conversions that can be described in a parse error.
trait DescribeError {
    fn describe(&self) -> Option<String>;
}

impl DescribeError for () {
    fn describe(&self) -> Option<String> {
        None
    }
}

impl DescribeError for &str {
    fn describe(&self) -> Option<String> {
        Some((*self).to_owned())
    }
}

impl DescribeError for String {
    fn describe(&self) -> Option<String> {
        Some(self.clone())
    }
}

impl DescribeError for ParseIntError {
    fn describe(&self) -> Option<String> {
        Some(format!("invalid number: {self}"))
    }
}

impl<'a, E: DescribeError> FromExternalError<&'a str, E> for ParseError<&'a str> {
    fn from_external_error(input: &'a str, _kind: ErrorKind, e: E) -> Self {
        Self {
            input,
            expected: None,
            message: e.describe(),
            unsupported: false,
        }
    }
}

type IResult<I, O, E = ParseError<I>> = nom::IResult<I, O, E>;

/// Matches the literal `token`, describing it as `expected` if it's missing.
fn expect<'a>(
    expected: &'static str,
    token: &'static str,
) -> impl Parser<&'a str, Output = &'a str, Error = ParseError<&'a str>> {
    nom::error::context(expected, tag(token))
}

/// Describes the start of `rest` for a parse error message: the next word or character, or the end of the file.
fn describe_found(rest: &str) -> String {
    let Some(first) = rest.chars().next() else {
        return "end of file".to_string();
    };
    let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
    let token: String = if is_word_char(first) {
        rest.chars()
            .take_while(|&c| is_word_char(c))
            .take(32)
            .collect()
    } else if first.is_control() {
        first.escape_debug().collect()
    } else {
        first.to_string()
    };
    format!("`{token}`")
}

/// Returns the line and column (both starting at 1, with the column counted in characters) of the start of `rest`,
/// which must be a suffix of `input`.
fn line_and_column(input: &str, rest: &str) -> (usize, usize) {
    let offset = input.len() - rest.len();
    let before = &input[..offset];
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let column = before[line_start..].chars().count() + 1;
    (line, column)
}

/// Builds an [`Error::Parse`] for an error at the start of `rest`, which must be a suffix of `input`.
fn parse_error_at(file: &Path, input: &str, rest: &str, message: String) -> Error {
    let (line, column) = line_and_column(input, rest);
    Error::Parse {
        file: file.to_path_buf(),
        line,
        column,
        message,
    }
}

/// Parses the contents of the `.proto` file at `file`, reporting any error with its line and column.
///
/// A leading UTF-8 byte order mark (which some editors write) is ignored, as in protoc.
pub(crate) fn parse_proto_file(input: &str, file: &Path) -> Result<FileDescriptor, Error> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    match parse_file_descriptor(input) {
        Ok(("", descriptor)) => Ok(descriptor),
        Ok((rest, _)) => Err(parse_error_at(
            file,
            input,
            rest,
            format!(
                "expected `syntax`, `package`, `import`, `option`, `message`, `enum`, `service`, or `extend`, found {}",
                describe_found(rest)
            ),
        )),
        Err(nom::Err::Error(e) | nom::Err::Failure(e)) => {
            let message = match (e.message, e.expected) {
                (Some(message), _) => message,
                (None, Some(expected)) => {
                    format!("expected {expected}, found {}", describe_found(e.input))
                }
                (None, None) => format!("unexpected {}", describe_found(e.input)),
            };
            if e.unsupported {
                let (line, column) = line_and_column(input, e.input);
                Err(Error::Unsupported {
                    file: file.to_path_buf(),
                    line,
                    column,
                    message,
                })
            } else {
                Err(parse_error_at(file, input, e.input, message))
            }
        }
        // Only complete parsers are used, which never return `Incomplete`.
        Err(nom::Err::Incomplete(_)) => Err(parse_error_at(
            file,
            input,
            "",
            "unexpected end of file".to_string(),
        )),
    }
}

#[derive(Debug, Clone)]
enum ParsingStageFrequencyToken {
    Optional,
    Repeated,
    Required,
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
enum MessageEvent {
    Message(Message),
    Enumerator(Enumeration),
    Field(Field),
    ReservedNums(Vec<RangeInclusive<u32>>),
    ReservedNames(Vec<String>),
    OneOf(OneOf),
    Ignore,
}

#[derive(Debug, Clone)]
enum EnumEvent {
    Field((String, i32, Option<String>)),
    AllowAlias(bool),
    ReservedNums(Vec<RangeInclusive<i32>>),
    ReservedNames(Vec<String>),
    Ignore,
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
enum Event {
    Syntax(Syntax),
    Import(PathBuf),
    Package(String),
    Message(Message),
    Enum(Enumeration),
    Ignore,
}

/// The contents of a `reserved` statement, before the numbers are checked against the range allowed for them.
#[derive(Debug, Clone)]
enum Reserved {
    /// Reserved numbers, as inclusive ranges.
    Ranges(Vec<(i128, i128)>),
    /// Reserved names.
    Names(Vec<String>),
}

/// Returns a failure (which is not backtracked over) with the given message, at the start of `input`.
fn fail<T>(input: &str, message: impl Into<String>) -> IResult<&str, T> {
    Err(nom::Err::Failure(ParseError::with_message(input, message)))
}

/// Returns whether `c` can appear in an identifier.
fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Matches the keyword `kw`, which must not be immediately followed by an identifier character or `.`.
///
/// This ensures that keywords aren't matched at the start of a longer name, e.g. that `int32` doesn't match the start of
/// the message type `int32Thing`, or `stream` the start of the (qualified) type `stream.Request`.
fn keyword<'a>(
    kw: &'static str,
) -> impl Parser<&'a str, Output = &'a str, Error = ParseError<&'a str>> {
    terminated(tag(kw), not(satisfy(|c| is_ident_char(c) || c == '.')))
}

/// Matches a comma separator, with optional whitespace around it.
fn comma(input: &str) -> IResult<&str, ()> {
    value((), (many0(br), tag(","), many0(br))).parse(input)
}

/// Matches a `.` in a qualified name, which (as in protoc) may be surrounded by whitespace and comments.
fn name_separator(input: &str) -> IResult<&str, ()> {
    value((), (many0(br), tag("."), many0(br))).parse(input)
}

/// Parses a possibly qualified name, such as `Foo`, `foo.Bar` or `.foo.Bar`, returning it without any whitespace or
/// comments around its `.`s.
fn qualifiable_name(input: &str) -> IResult<&str, String> {
    map(
        pair(
            opt(terminated(tag("."), many0(br))),
            separated_list1(name_separator, word_ref),
        ),
        |(leading, parts)| {
            let mut name = String::from(leading.unwrap_or_default());
            name.push_str(&parts.join("."));
            name
        },
    )
    .parse(input)
}

fn word_ref(input: &str) -> IResult<&str, &str> {
    recognize(pair(
        alt((
            // I would really rather just take in 1 alphabetic
            // character, but just using `alpha1()` is also technically
            // correct for our use case and is simpler to implement in
            // nom apparently
            alpha1,
            tag("_"),
        )),
        many0(alt((alphanumeric1, tag("_")))),
    ))
    .parse(input)
}

fn word(input: &str) -> IResult<&str, String> {
    map(word_ref, |word| word.to_owned()).parse(input)
}

/// Parses an unsigned integer literal, which (as in protobuf) can be decimal, octal (with a leading `0`, e.g. `017`), or
/// hexadecimal (with a leading `0x` or `0X`).
fn int_lit(input: &str) -> IResult<&str, u64> {
    terminated(
        alt((
            preceded(
                pair(char('0'), alt((char('x'), char('X')))),
                map_res(hex_digit1, |s: &str| u64::from_str_radix(s, 16)),
            ),
            map_res(digit1, |s: &str| {
                if s.len() > 1 && s.starts_with('0') {
                    u64::from_str_radix(&s[1..], 8)
                } else {
                    s.parse()
                }
            }),
        )),
        // A number can't run straight into an identifier (e.g. `1a` or `0x`), or be the start of a float.
        not(satisfy(|c| is_ident_char(c) || c == '.')),
    )
    .parse(input)
}

/// Parses an integer literal with an optional leading `-`.
fn signed_int_lit(input: &str) -> IResult<&str, i128> {
    map(
        pair(opt(terminated(char('-'), many0(br))), int_lit),
        |(sign, magnitude)| {
            let magnitude = i128::from(magnitude);
            if sign.is_some() {
                -magnitude
            } else {
                magnitude
            }
        },
    )
    .parse(input)
}

/// Parses a field number.
fn field_number(input: &str) -> IResult<&str, u32> {
    map_res(int_lit, |n| {
        u32::try_from(n).map_err(|_| format!("invalid number: {n} is too large for a field number"))
    })
    .parse(input)
}

/// Parses an enum value number, which is a signed 32-bit integer.
fn enum_value_number(input: &str) -> IResult<&str, i32> {
    map_res(signed_int_lit, |n| {
        i32::try_from(n).map_err(|_| {
            format!(
                "invalid number: {n} is out of range for an enum value (a 32-bit signed integer)"
            )
        })
    })
    .parse(input)
}

/// Matches a line comment, which (as in protoc) runs up to the next line feed or the end of the file, so that it may
/// contain carriage returns (e.g. in files with mixed or classic Mac OS line endings).
fn comment(input: &str) -> IResult<&str, ()> {
    value((), pair(tag("//"), take_till(|c| c == '\n'))).parse(input)
}

fn block_comment(input: &str) -> IResult<&str, ()> {
    value((), (tag("/*"), take_until("*/"), tag("*/"))).parse(input)
}

/// Returns whether `c` is whitespace, which (as in protoc) includes form feeds and vertical tabs.
fn is_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n' | '\x0b' | '\x0c')
}

/// Matches a word break: whitespace or comments.
fn br(input: &str) -> IResult<&str, ()> {
    value(
        (),
        many1(alt((
            value((), take_while1(is_whitespace)),
            comment,
            block_comment,
        ))),
    )
    .parse(input)
}

/// Decodes the escape sequences in the raw contents of a string literal (as returned by [`quoted_string_ref`]).
///
/// Supports the same escapes as `protoc`: `\a`, `\b`, `\f`, `\n`, `\r`, `\t`, `\v`, `\\`, `\'`, `\"`, `\?`, octal
/// (`\0` to `\377`), hexadecimal (`\xH` or `\xHH`), and Unicode (`\uHHHH` and `\UHHHHHHHH`) escapes.
fn unescape(raw: &str, out: &mut Vec<u8>) -> Result<(), String> {
    /// Takes up to `max` digits in the given radix from `chars`, returning their value and how many there were.
    fn take_digits(
        chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
        radix: u32,
        max: usize,
    ) -> (u32, usize) {
        let mut value = 0u32;
        let mut count = 0;
        while count < max {
            match chars.peek().and_then(|c| c.to_digit(radix)) {
                Some(d) => {
                    value = value * radix + d;
                    count += 1;
                    chars.next();
                }
                None => break,
            }
        }
        (value, count)
    }

    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buf = [0; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }

        // `quoted_string_ref` only accepts a backslash followed by another character.
        let escape = chars.next().unwrap_or('\\');
        let byte = match escape {
            'a' => 0x07,
            'b' => 0x08,
            'f' => 0x0c,
            'n' => b'\n',
            'r' => b'\r',
            't' => b'\t',
            'v' => 0x0b,
            '\\' | '\'' | '"' | '?' => escape as u8,
            '0'..='7' => {
                let (rest, count) = take_digits(&mut chars, 8, 2);
                let value = (escape as u32 - '0' as u32) * 8u32.pow(count as u32) + rest;
                u8::try_from(value)
                    .map_err(|_| format!("octal escape `\\{value:o}` is out of range"))?
            }
            'x' | 'X' => match take_digits(&mut chars, 16, 2) {
                (_, 0) => return Err("`\\x` must be followed by a hexadecimal digit".to_string()),
                // At most two hex digits, so this always fits.
                (value, _) => value as u8,
            },
            'u' | 'U' => {
                let digits = if escape == 'u' { 4 } else { 8 };
                let (value, count) = take_digits(&mut chars, 16, digits);
                let c = char::from_u32(value).filter(|_| count == digits).ok_or_else(|| {
                    format!("`\\{escape}` must be followed by {digits} hexadecimal digits forming a valid Unicode code point")
                })?;
                let mut buf = [0; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                continue;
            }
            other => return Err(format!("invalid escape sequence `\\{other}` in string")),
        };
        out.push(byte);
    }
    Ok(())
}

/// Parses a single quoted string literal (single or double quotes), honoring backslash escapes.
///
/// Returns the raw contents between the quotes, with escape sequences left as written.
fn quoted_string_ref(input: &str) -> IResult<&str, &str> {
    fn quoted<'a>(
        quote: char,
    ) -> impl Parser<&'a str, Output = &'a str, Error = ParseError<&'a str>> {
        delimited(
            char(quote),
            recognize(many0(alt((
                recognize(pair(char('\\'), anychar)),
                is_not(if quote == '"' { "\"\\\n" } else { "'\\\n" }),
            )))),
            char(quote),
        )
    }

    alt((quoted('"'), quoted('\''))).parse(input)
}

/// Parses one or more adjacent string literals (which protobuf concatenates), returning the
/// raw contents of each literal.
fn string_constant(input: &str) -> IResult<&str, Vec<&str>> {
    separated_list1(many0(br), quoted_string_ref).parse(input)
}

/// Parses one or more adjacent string literals (single or double quoted), returning their concatenated contents with
/// escape sequences decoded.
fn string_lit(input: &str) -> IResult<&str, String> {
    map_res(string_constant, |parts| {
        let mut bytes = Vec::new();
        for part in parts {
            unescape(part, &mut bytes)?;
        }
        String::from_utf8(bytes).map_err(|_| "string is not valid UTF-8".to_string())
    })
    .parse(input)
}

fn syntax(input: &str) -> IResult<&str, Syntax> {
    preceded(
        keyword("syntax"),
        cut(delimited(
            (many0(br), expect("`=`", "="), many0(br)),
            nom::error::context(
                "`\"proto2\"` or `\"proto3\"`",
                map_res(string_lit, |s| match s.as_str() {
                    "proto2" => Ok(Syntax::Proto2),
                    "proto3" => Ok(Syntax::Proto3),
                    other => Err(format!(
                        "unknown syntax \"{other}\", expected \"proto2\" or \"proto3\""
                    )),
                }),
            ),
            pair(many0(br), expect("`;`", ";")),
        )),
    )
    .parse(input)
}

/// Rejects an `edition` statement (e.g. `edition = "2023";`), as editions aren't supported.
fn edition(input: &str) -> IResult<&str, ()> {
    let (_, edition) = preceded(
        (keyword("edition"), many0(br), tag("="), many0(br)),
        opt(string_lit),
    )
    .parse(input)?;
    let found = edition
        .map(|e| format!(" (found `edition = \"{e}\";`)"))
        .unwrap_or_default();
    Err(nom::Err::Failure(ParseError::unsupported(
        input,
        format!(
            "editions are not supported{found}; use `syntax = \"proto2\";` or `syntax = \"proto3\";` instead"
        ),
    )))
}

/// Parses an `import` statement, including `import public` and `import weak`, returning the imported path.
fn import(input: &str) -> IResult<&str, PathBuf> {
    preceded(
        (
            keyword("import"),
            many0(br),
            opt(terminated(
                alt((keyword("public"), keyword("weak"))),
                many0(br),
            )),
        ),
        cut(terminated(
            nom::error::context("a quoted file path", map(string_lit, PathBuf::from)),
            pair(many0(br), expect("`;`", ";")),
        )),
    )
    .parse(input)
}

fn package(input: &str) -> IResult<&str, String> {
    preceded(
        pair(keyword("package"), many1(br)),
        cut(terminated(
            nom::error::context("a package name", qualifiable_name),
            pair(many0(br), expect("`;`", ";")),
        )),
    )
    .parse(input)
}

/// Parses a range of numbers in a `reserved` or `extensions` statement: `N`, `N to M`, or `N to max` (where `max` is
/// the given value).
fn number_range(max: i128) -> impl FnMut(&str) -> IResult<&str, (i128, i128)> {
    move |input| {
        let (rest, start) = signed_int_lit(input)?;
        let (rest, end) = opt(preceded(
            (many0(br), keyword("to"), many0(br)),
            cut(nom::error::context(
                "a number or `max`",
                alt((value(max, keyword("max")), signed_int_lit)),
            )),
        ))
        .parse(rest)?;
        Ok((rest, (start, end.unwrap_or(start))))
    }
}

/// Parses a `reserved` statement, reserving either numbers (and ranges of numbers, where `max` is the given value) or
/// names.
fn reserved(max: i128) -> impl FnMut(&str) -> IResult<&str, Reserved> {
    move |input| {
        preceded(
            pair(keyword("reserved"), many0(br)),
            cut(terminated(
                nom::error::context(
                    "reserved numbers or names",
                    alt((
                        map(separated_list1(comma, string_lit), Reserved::Names),
                        map(separated_list1(comma, number_range(max)), Reserved::Ranges),
                    )),
                ),
                pair(many0(br), expect("`,` or `;`", ";")),
            )),
        )
        .parse(input)
    }
}

/// Converts the ranges of a `reserved` statement (at the start of `input`) into ranges of `T`, which must be within
/// `min..=max`.
fn reserved_ranges<'a, T: TryFrom<i128>>(
    input: &'a str,
    ranges: Vec<(i128, i128)>,
    min: i128,
    max: i128,
    what: &str,
) -> Result<Vec<RangeInclusive<T>>, nom::Err<ParseError<&'a str>>> {
    ranges
        .into_iter()
        .map(|(start, end)| {
            let message = if start > end {
                format!("invalid reserved range {start} to {end}: the end is before the start")
            } else if start < min || end > max {
                format!("invalid reserved range {start} to {end}: {what} must be between {min} and {max}")
            } else {
                match (T::try_from(start), T::try_from(end)) {
                    (Ok(start), Ok(end)) => return Ok(start..=end),
                    _ => unreachable!("range checked above"),
                }
            };
            Err(nom::Err::Failure(ParseError::with_message(input, message)))
        })
        .collect()
}

/// Parses a `reserved` statement in a message.
fn message_reserved(input: &str) -> IResult<&str, MessageEvent> {
    let (rest, reserved) = reserved(i128::from(MAX_FIELD_NUMBER))(input)?;
    let event = match reserved {
        Reserved::Names(names) => MessageEvent::ReservedNames(names),
        Reserved::Ranges(ranges) => MessageEvent::ReservedNums(reserved_ranges(
            input,
            ranges,
            1,
            i128::from(MAX_FIELD_NUMBER),
            "field numbers",
        )?),
    };
    Ok((rest, event))
}

/// Parses a `reserved` statement in an enum.
fn enum_reserved(input: &str) -> IResult<&str, EnumEvent> {
    let (rest, reserved) = reserved(i128::from(i32::MAX))(input)?;
    let event = match reserved {
        Reserved::Names(names) => EnumEvent::ReservedNames(names),
        Reserved::Ranges(ranges) => EnumEvent::ReservedNums(reserved_ranges(
            input,
            ranges,
            i128::from(i32::MIN),
            i128::from(i32::MAX),
            "enum values",
        )?),
    };
    Ok((rest, event))
}

/// Parses (and ignores) an `extensions` statement, e.g. `extensions 100 to 199, 1000 to max;`.
fn extensions(input: &str) -> IResult<&str, ()> {
    value(
        (),
        preceded(
            pair(keyword("extensions"), many1(br)),
            cut((
                separated_list1(
                    comma,
                    nom::error::context(
                        "an extension range",
                        number_range(i128::from(MAX_FIELD_NUMBER)),
                    ),
                ),
                many0(br),
                many0(terminated(option_list, many0(br))),
                expect("`,` or `;`", ";"),
            )),
        ),
    )
    .parse(input)
}

/// Parses an aggregate (text format) option value such as `{ a: 1 b: "}" }`, with balanced braces.
fn aggregate_constant(input: &str) -> IResult<&str, &str> {
    aggregate_constant_at(1)(input)
}

/// Parses an aggregate option value at the given nesting depth (where the outermost braces have depth 1).
fn aggregate_constant_at(depth: usize) -> impl FnMut(&str) -> IResult<&str, &str> {
    move |input| {
        if depth > MAX_AGGREGATE_DEPTH && input.starts_with('{') {
            return fail(
                input,
                format!(
                    "aggregate option value is nested too deeply (the limit is {MAX_AGGREGATE_DEPTH} levels)"
                ),
            );
        }
        recognize(delimited(
            char('{'),
            many0(alt((
                aggregate_constant_at(depth + 1),
                quoted_string_ref,
                recognize(comment),
                recognize(block_comment),
                is_not("{}\"'/"),
                tag("/"),
            ))),
            char('}'),
        ))
        .parse(input)
    }
}

/// Parses an option constant:
/// - quoted strings (single or double quotes, with escapes, adjacent literals concatenated)
/// - identifiers, including `true`/`false`, enum values, and `inf`/`nan`
/// - signed integers (decimal, octal, hex) and floats, including `-inf`/`-nan`
/// - aggregate values in braces
///
/// The constant is returned as written in the source.
fn option_constant(input: &str) -> IResult<&str, &str> {
    alt((
        recognize(string_constant),
        aggregate_constant,
        recognize(qualifiable_name),
        recognize(pair(
            opt(alt((char('-'), char('+')))),
            alt((
                recognize((char('0'), alt((char('x'), char('X'))), hex_digit1)),
                recognize_float,
                word_ref,
            )),
        )),
    ))
    .parse(input)
}

/// Parses an option name, which can be:
/// - A simple identifier: `packed`
/// - A dotted name: `foo.bar`
/// - A parenthesized extension, optionally followed by sub-field names: `(gogoproto.nullable)`,
///   `(my.opt).field`
fn option_name(input: &str) -> IResult<&str, &str> {
    let extension = || recognize((char('('), many0(br), qualifiable_name, many0(br), char(')')));
    recognize(pair(
        alt((extension(), word_ref)),
        many0(pair(name_separator, alt((extension(), word_ref)))),
    ))
    .parse(input)
}

/// Parses a single `name = constant` option entry.
fn option_entry(input: &str) -> IResult<&str, (&str, &str)> {
    separated_pair(
        option_name,
        delimited(many0(br), expect("`=`", "="), many0(br)),
        nom::error::context("an option value", option_constant),
    )
    .parse(input)
}

/// Parses a bracketed, comma-separated option list: `[packed = true, deprecated = true]`.
fn option_list(input: &str) -> IResult<&str, Vec<(&str, &str)>> {
    preceded(
        pair(tag("["), many0(br)),
        cut(terminated(
            separated_list1(comma, nom::error::context("an option", option_entry)),
            pair(many0(br), expect("`,` or `]`", "]")),
        )),
    )
    .parse(input)
}

/// Parses an option statement, such as `option java_package = "com.example";` or
/// `option (my.opt) = { a: 1; b: "x" };`, returning the option name and value as written.
fn option_statement(input: &str) -> IResult<&str, (&str, &str)> {
    preceded(
        pair(keyword("option"), many0(br)),
        cut(terminated(
            nom::error::context("an option name", option_entry),
            pair(many0(br), expect("`;`", ";")),
        )),
    )
    .parse(input)
}

/// Parses and ignores an option statement.
fn option_ignore(input: &str) -> IResult<&str, ()> {
    value((), option_statement).parse(input)
}

/// Parses an empty statement (a lone `;`), which protobuf allows wherever a statement is allowed.
fn empty_statement(input: &str) -> IResult<&str, ()> {
    value((), tag(";")).parse(input)
}

/// Parses a field label, and the whitespace (if any) between it and the field's type.
///
/// Unlike other keywords, a label may be immediately followed by a `.`: a label is always followed by a type, so (as in
/// protoc) `optional.pkg.T` is the label `optional` followed by the fully qualified type `.pkg.T`.
fn frequency(input: &str) -> IResult<&str, ParsingStageFrequencyToken> {
    fn label<'a>(
        kw: &'static str,
    ) -> impl Parser<&'a str, Output = &'a str, Error = ParseError<&'a str>> {
        terminated(
            tag(kw),
            alt((value((), many1(br)), value((), peek(char('.'))))),
        )
    }
    alt((
        value(ParsingStageFrequencyToken::Optional, label("optional")),
        value(ParsingStageFrequencyToken::Repeated, label("repeated")),
        value(ParsingStageFrequencyToken::Required, label("required")),
    ))
    .parse(input)
}

fn field_type(input: &str) -> IResult<&str, FieldType> {
    alt((
        map(map_field, |(k, v)| FieldType::Map(Box::new(k), Box::new(v))),
        non_map_field_type,
    ))
    .parse(input)
}

/// Parses a scalar field type, such as `int32` or `string`.
fn scalar_field_type(input: &str) -> IResult<&str, FieldType> {
    alt((
        value(FieldType::Int32, keyword("int32")),
        value(FieldType::Int64, keyword("int64")),
        value(FieldType::Uint32, keyword("uint32")),
        value(FieldType::Uint64, keyword("uint64")),
        value(FieldType::Sint32, keyword("sint32")),
        value(FieldType::Sint64, keyword("sint64")),
        value(FieldType::Fixed32, keyword("fixed32")),
        value(FieldType::Sfixed32, keyword("sfixed32")),
        value(FieldType::Fixed64, keyword("fixed64")),
        value(FieldType::Sfixed64, keyword("sfixed64")),
        value(FieldType::Bool, keyword("bool")),
        value(FieldType::String, keyword("string")),
        value(FieldType::Bytes, keyword("bytes")),
        value(FieldType::Float, keyword("float")),
        value(FieldType::Double, keyword("double")),
    ))
    .parse(input)
}

/// Parses a field type other than a map, which is a scalar type or a (possibly qualified) message or enum type name.
fn non_map_field_type(input: &str) -> IResult<&str, FieldType> {
    alt((
        scalar_field_type,
        map(qualifiable_name, FieldType::MessageOrEnum),
    ))
    .parse(input)
}

fn map_field(input: &str) -> IResult<&str, (FieldType, FieldType)> {
    preceded(
        (keyword("map"), many0(br), tag("<")),
        cut(delimited(
            many0(br),
            separated_pair(
                // Map keys and values can't themselves be maps.
                nom::error::context("a map key type", non_map_field_type),
                delimited(many0(br), expect("`,`", ","), many0(br)),
                nom::error::context("a map value type", non_map_field_type),
            ),
            pair(many0(br), expect("`>`", ">")),
        )),
    )
    .parse(input)
}

/// Rejects a group field (e.g. `optional group Result = 1 { ... }`), as groups aren't supported.
///
/// This must be tried after the field's label (if any).
fn group_field(input: &str) -> IResult<&str, ()> {
    let _ = (keyword("group"), many1(br), word, many0(br), tag("=")).parse(input)?;
    Err(nom::Err::Failure(ParseError::unsupported(
        input,
        "group fields are not supported (groups are deprecated); use a nested message type and a message field \
         instead",
    )))
}

fn default_check<'a>(
    syntax: Syntax,
    typ: FieldType,
    key_vals: &[(&'a str, &'a str)],
) -> Result<Option<String>, &'a str> {
    for &(k, v) in key_vals.iter() {
        if k == "default" {
            return match (syntax, typ) {
                (Syntax::Proto2, FieldType::String | FieldType::Bytes) => {
                    // Strip the compulsory quotes, joining adjacent literals. Escapes are kept as written.
                    match string_constant(v) {
                        Ok(("", parts)) => Ok(Some(parts.concat())),
                        _ => Err("Default value must be wrapped in inverted commas!"),
                    }
                }
                (Syntax::Proto2, _) => Ok(Some(v.to_owned())),
                (Syntax::Proto3, _) => Ok(Some(v.to_owned())),
            };
        }
    }
    Ok(None)
}

fn packed_check<'a>(key_vals: &[(&'a str, &'a str)]) -> Result<Option<bool>, &'a str> {
    match key_vals.iter().find(|&&(k, _)| k == "packed") {
        None => Ok(None),
        Some(&(_, "true")) => Ok(Some(true)),
        Some(&(_, "false")) => Ok(Some(false)),
        Some(_) => Err("packed option must be `true` or `false`"),
    }
}

impl TryFrom<(Syntax, FieldType, Option<ParsingStageFrequencyToken>)> for Frequency {
    type Error = &'static str;

    fn try_from(
        value: (Syntax, FieldType, Option<ParsingStageFrequencyToken>),
    ) -> Result<Self, Self::Error> {
        match value {
            (Syntax::Proto2, FieldType::Map(..), _) => {
                Ok(Frequency::Proto2Frequency(Proto2Frequency::Map))
            }
            (Syntax::Proto2, _, Some(ParsingStageFrequencyToken::Required)) => {
                Ok(Frequency::Proto2Frequency(Proto2Frequency::Required))
            }
            (Syntax::Proto2, _, Some(ParsingStageFrequencyToken::Optional)) => {
                Ok(Frequency::Proto2Frequency(Proto2Frequency::Optional))
            }
            (Syntax::Proto2, _, Some(ParsingStageFrequencyToken::Repeated)) => {
                Ok(Frequency::Proto2Frequency(Proto2Frequency::Repeated))
            }
            (Syntax::Proto2, _, None) => Ok(Frequency::Proto2Frequency(Proto2Frequency::Optional)),
            (Syntax::Proto3, FieldType::Map(..), _) => {
                Ok(Frequency::Proto3Frequency(Proto3Frequency::Map))
            }
            (Syntax::Proto3, _, Some(ParsingStageFrequencyToken::Required)) => {
                Ok(Frequency::Proto3Frequency(Proto3Frequency::Optional))
            }
            (Syntax::Proto3, _, Some(ParsingStageFrequencyToken::Optional)) => {
                Ok(Frequency::Proto3Frequency(Proto3Frequency::Optional))
            }
            (Syntax::Proto3, _, Some(ParsingStageFrequencyToken::Repeated)) => {
                Ok(Frequency::Proto3Frequency(Proto3Frequency::Repeated))
            }
            (Syntax::Proto3, _, None) => Ok(Frequency::Proto3Frequency(Proto3Frequency::Default)),
        }
    }
}

fn field_generic<F>(syntax: Syntax, freq_func: F) -> impl FnMut(&str) -> IResult<&str, Field>
where
    F: Fn(
        (Syntax, FieldType, Option<ParsingStageFrequencyToken>),
    ) -> Result<Frequency, &'static str>,
{
    move |input| -> IResult<&str, Field> {
        let (after_label, freq) = opt(frequency).parse(input)?;
        if let Err(e @ nom::Err::Failure(_)) = group_field(after_label) {
            return Err(e);
        }

        let (rest, (typ, name, (number, option_lists))) = (
            terminated(field_type, many0(br)),
            terminated(word, (many0(br), tag("="), many0(br))),
            // Once we've seen `<type> <name> =`, this can only be a field.
            cut(pair(
                nom::error::context("a field number", field_number),
                delimited(
                    many0(br),
                    many0(terminated(option_list, many0(br))),
                    expect("`;`", ";"),
                ),
            )),
        )
            .parse(after_label)?;

        let key_vals: Vec<_> = option_lists.into_iter().flatten().collect();
        let field = (|| {
            Ok::<Field, &str>(Field {
                frequency: freq_func((syntax, typ.clone(), freq))?,
                number,
                default: default_check(syntax, typ.clone(), &key_vals)?,
                packed: packed_check(&key_vals)?,
                typ,
                name: name.clone(),
                doc: leading_comment(input),
                proto_name: String::new(),
                position: position(after_label),
            })
        })()
        .map_err(|e| {
            nom::Err::Failure(ParseError::with_message(
                input,
                format!("invalid field '{name}': {e}"),
            ))
        })?;
        Ok((rest, field))
    }
}

fn message_field(syntax: Syntax) -> impl FnMut(&str) -> IResult<&str, Field> {
    field_generic(syntax, TryInto::try_into)
}

fn oneof_message_field(syntax: Syntax) -> impl FnMut(&str) -> IResult<&str, Field> {
    field_generic(syntax, |(syntax, _, _)| {
        Ok(match syntax {
            Syntax::Proto2 => Frequency::Proto2Frequency(Proto2Frequency::Required),
            Syntax::Proto3 => Frequency::Proto3Frequency(Proto3Frequency::Optional),
        })
    })
}

fn one_of(syntax: Syntax) -> impl FnMut(&str) -> IResult<&str, OneOf> {
    move |input| {
        let (rest, (name, fields)) = preceded(
            pair(keyword("oneof"), many1(br)),
            cut(pair(
                nom::error::context("a oneof name", word),
                delimited(
                    pair(many0(br), expect("`{`", "{")),
                    many0(alt((
                        map(oneof_message_field(syntax), Some),
                        value(None, option_ignore),
                        value(None, empty_statement),
                        value(None, br),
                    ))),
                    expect("a field or `}`", "}"),
                ),
            )),
        )
        .parse(input)?;

        let fields: Vec<Field> = fields.into_iter().flatten().collect();
        if fields.is_empty() {
            return fail(
                input,
                format!("oneof '{name}' must contain at least one field"),
            );
        }
        Ok((
            rest,
            OneOf {
                name,
                fields,
                package: "".to_string(),
                module: "".to_string(),
                doc: leading_comment(input),
                proto_name: String::new(),
            },
        ))
    }
}

/// Parses the request or response type of an `rpc` method, which may be qualified and streamed (e.g.
/// `stream .foo.Request`).
fn rpc_type(input: &str) -> IResult<&str, ()> {
    value(
        (),
        pair(
            opt(terminated(keyword("stream"), many1(br))),
            qualifiable_name,
        ),
    )
    .parse(input)
}

fn rpc_function_declaration(input: &str) -> IResult<&str, ()> {
    value(
        (),
        preceded(
            pair(keyword("rpc"), many1(br)),
            cut((
                terminated(nom::error::context("a method name", word), many0(br)),
                delimited(
                    pair(expect("`(`", "("), many0(br)),
                    nom::error::context("a request type", rpc_type),
                    pair(many0(br), expect("`)`", ")")),
                ),
                delimited(
                    (
                        many0(br),
                        expect("`returns`", "returns"),
                        many0(br),
                        expect("`(`", "("),
                        many0(br),
                    ),
                    nom::error::context("a response type", rpc_type),
                    pair(many0(br), expect("`)`", ")")),
                ),
                preceded(
                    many0(br),
                    nom::error::context(
                        "`;` or `{`",
                        alt((
                            value(
                                (),
                                delimited(
                                    pair(tag("{"), many0(br)),
                                    many0(alt((option_ignore, empty_statement, br))),
                                    expect("an option or `}`", "}"),
                                ),
                            ),
                            empty_statement,
                        )),
                    ),
                ),
            )),
        ),
    )
    .parse(input)
}

fn rpc_service(input: &str) -> IResult<&str, ()> {
    value(
        (),
        preceded(
            pair(keyword("service"), many1(br)),
            cut(pair(
                terminated(nom::error::context("a service name", word), many0(br)),
                delimited(
                    expect("`{`", "{"),
                    many0(alt((
                        rpc_function_declaration,
                        option_ignore,
                        empty_statement,
                        br,
                    ))),
                    expect("an `rpc` method, option, or `}`", "}"),
                ),
            )),
        ),
    )
    .parse(input)
}

/// The maximum nesting depth of messages, which is the same as protoc's.
///
/// Parsing is recursive, so this also bounds the stack space used while parsing.
const MAX_MESSAGE_DEPTH: usize = 32;

/// The maximum nesting depth of braces in aggregate option values.
const MAX_AGGREGATE_DEPTH: usize = 64;

/// Parses a statement in the body of a message at the given nesting depth (where top-level messages have depth 1).
fn message_event(syntax: Syntax, depth: usize) -> impl FnMut(&str) -> IResult<&str, MessageEvent> {
    move |input| {
        alt((
            message_reserved,
            // Options must be tried before fields, as `option foo = bar;` looks like the start of a field (and fields
            // commit once they've seen `=`).
            value(MessageEvent::Ignore, option_ignore),
            value(MessageEvent::Ignore, extensions),
            value(MessageEvent::Ignore, extend_block(syntax)),
            map(message_field(syntax), MessageEvent::Field),
            map(message_at(syntax, depth + 1), MessageEvent::Message),
            map(enumerator, MessageEvent::Enumerator),
            map(one_of(syntax), MessageEvent::OneOf),
            value(MessageEvent::Ignore, empty_statement),
            value(MessageEvent::Ignore, br),
        ))
        .parse(input)
    }
}

/// Parses a top-level message.
fn message(syntax: Syntax) -> impl FnMut(&str) -> IResult<&str, Message> {
    message_at(syntax, 1)
}

/// Parses a message at the given nesting depth (where top-level messages have depth 1).
fn message_at(syntax: Syntax, depth: usize) -> impl FnMut(&str) -> IResult<&str, Message> {
    move |input| {
        let (body, _) = pair(keyword("message"), many1(br)).parse(input)?;
        if depth > MAX_MESSAGE_DEPTH {
            return fail(
                input,
                format!("messages are nested too deeply (the limit is {MAX_MESSAGE_DEPTH} levels)"),
            );
        }
        map(
            terminated(
                cut(pair(
                    terminated(nom::error::context("a message name", word), many0(br)),
                    delimited(
                        expect("`{`", "{"),
                        many0(message_event(syntax, depth)),
                        expect("a field, nested definition, or `}`", "}"),
                    ),
                )),
                opt(pair(many0(br), tag(";"))),
            ),
            |(name, events)| {
                let mut msg = Message {
                    name,
                    syntax,
                    doc: leading_comment(input),
                    ..Default::default()
                };
                for e in events {
                    match e {
                        MessageEvent::Field(f) => msg.fields.push(f),
                        // A message may contain any number of `reserved` statements, so accumulate them all.
                        MessageEvent::ReservedNums(r) => msg.reserved_nums.extend(r),
                        MessageEvent::ReservedNames(r) => msg.reserved_names.extend(r),
                        MessageEvent::Message(m) => msg.nested_messages.push(m),
                        MessageEvent::Enumerator(mut e) => {
                            e.syntax = syntax;
                            msg.nested_enums.push(e)
                        }
                        MessageEvent::OneOf(o) => msg.oneofs.push(o),
                        MessageEvent::Ignore => (),
                    }
                }
                msg
            },
        )
        .parse(body)
    }
}

/// Parses an enum value, returning its name, number, and leading comment.
fn enum_field(input: &str) -> IResult<&str, (String, i32, Option<String>)> {
    let (rest, (name, number)) = pair(
        terminated(word, (many0(br), tag("="), many0(br))),
        // Once we've seen `<name> =`, this can only be an enum value.
        cut(terminated(
            nom::error::context("an enum value number", enum_value_number),
            pair(
                many0(alt((
                    br,
                    // Enum value options (e.g. `deprecated`) are parsed and ignored.
                    value((), option_list),
                ))),
                expect("`;`", ";"),
            ),
        )),
    )
    .parse(input)?;
    Ok((rest, (name, number, leading_comment(input))))
}

/// Parses an option statement in an enum, recording `allow_alias` and ignoring any other options.
fn enum_option(input: &str) -> IResult<&str, EnumEvent> {
    let (rest, (name, value)) = option_statement(input)?;
    match (name, value) {
        ("allow_alias", "true") => Ok((rest, EnumEvent::AllowAlias(true))),
        ("allow_alias", "false") => Ok((rest, EnumEvent::AllowAlias(false))),
        ("allow_alias", _) => fail(input, "the `allow_alias` option must be `true` or `false`"),
        _ => Ok((rest, EnumEvent::Ignore)),
    }
}

fn enum_event(input: &str) -> IResult<&str, EnumEvent> {
    alt((
        // Values are tried first, so that values named like keywords (e.g. `option = 1;`) are accepted.
        map(enum_field, EnumEvent::Field),
        enum_reserved,
        enum_option,
        value(EnumEvent::Ignore, empty_statement),
        value(EnumEvent::Ignore, br),
    ))
    .parse(input)
}

fn enumerator(input: &str) -> IResult<&str, Enumeration> {
    let doc = || leading_comment(input);
    map(
        terminated(
            preceded(
                pair(keyword("enum"), many1(br)),
                cut(pair(
                    terminated(nom::error::context("an enum name", word), many0(br)),
                    delimited(
                        expect("`{`", "{"),
                        many0(enum_event),
                        expect("an enum value, option, or `}`", "}"),
                    ),
                )),
            ),
            opt(pair(many0(br), tag(";"))),
        ),
        |(name, events)| {
            let mut enumerator = Enumeration {
                name,
                doc: doc(),
                ..Default::default()
            };
            for event in events {
                match event {
                    EnumEvent::Field((name, number, doc)) => {
                        enumerator.fields.push((name, number));
                        enumerator.value_docs.push(doc);
                    }
                    EnumEvent::AllowAlias(allow) => enumerator.allow_alias = allow,
                    EnumEvent::ReservedNums(r) => enumerator.reserved_nums.extend(r),
                    EnumEvent::ReservedNames(r) => enumerator.reserved_names.extend(r),
                    EnumEvent::Ignore => {}
                }
            }
            enumerator
        },
    )
    .parse(input)
}

/// Parses and ignores an `extend` block (at the top level or in a message), e.g.:
/// ```protobuf
/// extend google.protobuf.FieldOptions {
///     optional bool nullable = 65001;
/// }
/// ```
///
/// Extensions are only used to define custom options, which don't affect code generation.
fn extend_block(syntax: Syntax) -> impl FnMut(&str) -> IResult<&str, ()> {
    move |input| {
        value(
            (),
            preceded(
                pair(keyword("extend"), many1(br)),
                cut((
                    nom::error::context("the name of the extended message", qualifiable_name),
                    many0(br),
                    expect("`{`", "{"),
                    many0(alt((value((), message_field(syntax)), empty_statement, br))),
                    expect("a field or `}`", "}"),
                )),
            ),
        )
        .parse(input)
    }
}

/// Determines the syntax of a file from its `syntax` statement, which must be the first statement in the file (if
/// present). Files without a `syntax` statement are proto2.
fn scan_syntax(input: &str) -> IResult<&str, Syntax> {
    map(preceded(many0(br), opt(syntax)), Option::unwrap_or_default).parse(input)
}

/// Parses a `.proto` file.
///
/// Leading comments of definitions are recorded as their docs (see [`crate::comments`]).
pub fn parse_file_descriptor(input: &str) -> IResult<&str, FileDescriptor> {
    with_source(input, || parse_file_descriptor_inner(input))
}

fn parse_file_descriptor_inner<'a>(input: &'a str) -> IResult<&'a str, FileDescriptor> {
    let (_, got_syntax) = scan_syntax(input)?;

    let parser = move |input: &'a str| -> IResult<&'a str, FileDescriptor> {
        map(
            many0(alt((
                map(syntax, Event::Syntax),
                value(Event::Ignore, edition),
                map(import, Event::Import),
                map(package, Event::Package),
                map(message(got_syntax), Event::Message),
                map(enumerator, Event::Enum),
                value(Event::Ignore, rpc_service),
                value(Event::Ignore, extend_block(got_syntax)),
                value(Event::Ignore, option_ignore),
                value(Event::Ignore, empty_statement),
                value(Event::Ignore, br),
            ))),
            |events| {
                let mut desc = FileDescriptor::default();
                for event in events {
                    match event {
                        Event::Syntax(s) => desc.syntax = s,
                        Event::Import(i) => desc.import_paths.push(i),
                        Event::Package(p) => desc.package = p,
                        Event::Message(m) => desc.messages.push(m),
                        Event::Enum(mut e) => {
                            e.syntax = got_syntax;
                            desc.enums.push(e)
                        }
                        Event::Ignore => (),
                    }
                }
                desc
            },
        )
        .parse(input)
    };

    parser(input)
}

#[cfg(test)]
mod test {
    use super::*;

    use std::path::Path;

    fn result_assert(cond: bool, msg: Option<&str>) -> Result<(), &str> {
        if cond { Ok(()) } else { Err(msg.unwrap_or("")) }
    }

    fn result_assert_eq<T: PartialEq>(o1: T, o2: T, msg: Option<&str>) -> Result<(), &str> {
        result_assert(o1 == o2, msg)
    }

    fn test_syntaxes<F>(test_func: F)
    where
        F: Fn(Syntax) -> Result<(), &'static str>,
    {
        test_func(Syntax::Proto2).unwrap_or_else(|msg| panic!("Proto 2 version failed\n{}", msg));
        test_func(Syntax::Proto3).unwrap_or_else(|msg| panic!("Proto 3 version failed\n{}", msg));
    }

    fn assert_complete<T>(parse: IResult<&str, T>) -> Result<T, &str> {
        let (rem, obj) = parse.expect("valid parse");
        result_assert_eq(rem, "", Some("expected no trailing data"))?;
        Ok(obj)
    }

    fn assert_desc(msg: &str) -> Result<FileDescriptor, &str> {
        let (rem, obj) = parse_file_descriptor(msg).expect("valid parse");
        result_assert_eq("", rem, Some("expected no trailing data"))?;
        Ok(obj)
    }

    #[test]
    fn test_message() {
        test_syntaxes(move |syntax: Syntax| -> Result<(), &str> {
            let msg = r#"message ReferenceData
            {
                repeated ScenarioInfo  scenarioSet = 1;
                repeated CalculatedObjectInfo calculatedObjectSet = 2;
                repeated RiskFactorList riskFactorListSet = 3;
                repeated RiskMaturityInfo riskMaturitySet = 4;
                repeated IndicatorInfo indicatorSet = 5;
                repeated RiskStrikeInfo riskStrikeSet = 6;
                repeated FreeProjectionList freeProjectionListSet = 7;
                repeated ValidationProperty ValidationSet = 8;
                repeated CalcProperties calcPropertiesSet = 9;
                repeated MaturityInfo maturitySet = 10;
            }"#;

            let (_, mess) = message(syntax)(msg).expect("valid parse");
            result_assert_eq(10, mess.fields.len(), None)?;
            Ok(())
        });
    }

    #[test]
    fn empty_message() {
        test_syntaxes(move |syntax| -> Result<(), &str> {
            let msg = r#"message Vec { }"#;
            let mess = assert_complete(message(syntax)(msg))?;
            result_assert_eq("Vec", &mess.name, None)?;
            result_assert_eq(0, mess.fields.len(), None)?;
            assert_desc(msg)?;
            Ok(())
        });
    }

    #[test]
    fn test_enum() {
        test_syntaxes(move |_| -> Result<(), &str> {
            let msg = r#"enum PairingStatus {
                DEALPAIRED        = 0;
                INVENTORYORPHAN   = 1;
                CALCULATEDORPHAN  = 2;
                CANCELED          = 3;
            }"#;

            let (_, mess) = enumerator(msg).expect("valid parse");
            result_assert_eq(4, mess.fields.len(), None)?;
            assert_desc(msg)?;
            Ok(())
        })
    }

    #[test]
    fn comment_vs_other_whitespace_behaviour() {
        // I think it would be nice to not combine parsing comments with parsing
        // other types of whitespace (like \n) at this level, but admittedly
        // it's a small matter
        assert_eq!("\n", comment("// foo\n").unwrap().0);
    }

    #[test]
    fn test_ignore() {
        let msg = r#"option optimize_for = SPEED;"#;

        match option_ignore(msg) {
            ::nom::IResult::Ok(_) => (),
            e => panic!("Expecting done {:?}", e),
        }

        let msg2 = r#"option (parenthesized) = 123;"#;

        match option_ignore(msg2) {
            ::nom::IResult::Ok(_) => (),
            e => panic!("Expecting done {:?}", e),
        }

        // Test option with semicolon inside quoted string
        let msg3 = r#"option go_package = "github.com/foo/bar;baz";"#;

        match option_ignore(msg3) {
            ::nom::IResult::Ok((rem, _)) => assert_eq!(rem, "", "expected no trailing data"),
            e => panic!("Expecting done {:?}", e),
        }

        assert_desc(msg).unwrap();
        assert_desc(msg2).unwrap();
        assert_desc(msg3).unwrap();
    }

    #[test]
    fn test_parse_descriptor_proto() {
        // Parse the real google descriptor.proto file
        let Some(root) = crate::conformance_protos_dir() else {
            return;
        };
        let content =
            std::fs::read_to_string(root.join("google/protobuf/descriptor.proto")).unwrap();
        let result = parse_file_descriptor(&content);
        assert!(
            result.is_ok(),
            "Failed to parse descriptor.proto: {:?}",
            result.err()
        );
    }

    #[test]
    fn test_parse_gogo_proto() {
        // Parse the gogo.proto file
        let Some(root) = crate::conformance_protos_dir() else {
            return;
        };
        let content =
            std::fs::read_to_string(root.join("github.com/gogo/protobuf/gogoproto/gogo.proto"))
                .unwrap();
        let result = parse_file_descriptor(&content);
        assert!(
            result.is_ok(),
            "Failed to parse gogo.proto: {:?}",
            result.err()
        );
    }

    #[test]
    fn test_parse_agent_payload_proto() {
        // Parse agent_payload.proto
        let Some(root) = crate::conformance_protos_dir() else {
            return;
        };
        let content = std::fs::read_to_string(root.join("real_world/agent_payload.proto")).unwrap();
        let result = parse_file_descriptor(&content);
        assert!(
            result.is_ok(),
            "Failed to parse agent_payload.proto: {:?}",
            result.err()
        );
    }

    #[test]
    fn test_comments() {
        assert_eq!("\nb", comment("// BOOM\nb").unwrap().0);
        assert_eq!("\nb", comment("//\nb").unwrap().0);
        assert_eq!("", comment("//").unwrap().0);
        assert_eq!("", block_comment("/**/").unwrap().0);
        assert_eq!("\nb", block_comment("/* BOOM */\nb").unwrap().0);
        assert_eq!("*/", block_comment("/*/* hi */*/").unwrap().0); // nested block comments not supported

        let msg = r#"
            // BOOM
            //
            /* BOOM */
            package foo.bar;//
            //
            // BOOM

            /* BOOM */
            message A {
                // BOOM
                enum E1 {
                    // BOOM

                    // BOOM
                    V1 = 1;

                    // BOOM
                    v2 = 2;
                }
                // BOOM

                enum E2 {
                    // BOOM
                }

                enum E3 { /* BOOM */ }
                // BOOM
                message B {
                    // BOOM
                    // BOOM
                    optional string b = 1;
                }
                message C {
                    // BOOM
                }
                message D { /* BOOM */ }
                required string a = 1;
            }
            "#;
        let desc = parse_file_descriptor(msg).unwrap().1;
        assert_eq!("foo.bar".to_string(), desc.package);
        assert_eq!(1, desc.messages.len());
        assert_eq!(3, desc.messages[0].nested_messages.len());
        assert_eq!(3, desc.messages[0].nested_enums.len());
        assert_desc(msg).unwrap();
    }

    #[test]
    fn test_import() {
        let msg = r#"syntax = "proto3";

    import "test_import_nested_imported_pb.proto";

    message ContainsImportedNested {
        optional ContainerForNested.NestedMessage m = 1;
        optional ContainerForNested.NestedEnum e = 2;
    }
    "#;
        let desc = parse_file_descriptor(msg).unwrap().1;
        assert_eq!(
            vec![Path::new("test_import_nested_imported_pb.proto")],
            desc.import_paths
        );
        assert_desc(msg).unwrap();
    }

    #[test]
    fn leading_comment() {
        let msg = r#"//foo
        message Bar {}"#;
        let desc = assert_desc(msg).unwrap();
        assert_eq!(1, desc.messages.len());
        assert_eq!("Bar", desc.messages[0].name);
        assert_eq!(0, desc.messages[0].fields.len());
        assert_desc(msg).unwrap();
    }

    #[test]
    fn test_package() {
        let msg = r#"
        package foo.bar;

    message ContainsImportedNested {
        optional ContainerForNested.NestedMessage m = 1;
        optional ContainerForNested.NestedEnum e = 2;
    }"#;
        let desc = parse_file_descriptor(msg).unwrap().1;
        assert_eq!("foo.bar".to_string(), desc.package);
        assert_desc(msg).unwrap();
    }

    #[test]
    fn test_message_option() {
        let msg = r#"message A {
            option (extension_option) = "hello, world!";
            option non_extension_option = 12345;

            optional int32 field = 1;
        }"#;

        let desc = parse_file_descriptor(msg).unwrap().1;
        assert_eq!(1, desc.messages.len());
    }

    #[test]
    fn test_enum_option() {
        let msg = r#"enum A {
            option (an_extension_option) = "value";
            option a_non_extension_option = 12345;
            TEST_FIELD = 0;
        }"#;
        let desc = parse_file_descriptor(msg).unwrap().1;
        assert_eq!(1, desc.enums.len());
    }

    #[test]
    fn test_enum_allow_alias() {
        let msg = r#"enum A {
            option allow_alias = true;
            STARTED = 0;
            RUNNING = 0;
        }
        enum B {
            option allow_alias=false ;
            X = 0;
        }
        enum C {
            option deprecated = true;
            Y = 0;
        }"#;
        let desc = parse_file_descriptor(msg).unwrap().1;
        assert_eq!(3, desc.enums.len());
        assert!(desc.enums[0].allow_alias);
        assert_eq!(desc.enums[0].fields.len(), 2);
        assert!(!desc.enums[1].allow_alias);
        assert!(!desc.enums[2].allow_alias);
    }

    #[test]
    fn test_nested_message() {
        let msg = r#"message A
    {
        message B {
            repeated int32 a = 1;
            optional string b = 2;
        }
        message C {
        }
        message D {}
        optional int32 b = 1;
    }"#;

        let desc = parse_file_descriptor(msg).unwrap().1;
        assert_eq!(1, desc.messages.len());
        assert_eq!(3, desc.messages[0].nested_messages.len());
        assert_desc(msg).unwrap();
    }

    #[test]
    fn test_map() {
        test_syntaxes(move |syntax: Syntax| -> Result<(), &str> {
            let msg = r#"message A
            {
                optional map<string, int32> b = 1;
            }"#;

            let mess = message(syntax)(msg);
            if let ::nom::IResult::Ok((_, mess)) = mess {
                result_assert_eq(1, mess.fields.len(), None)?;
                match mess.fields[0].typ {
                    FieldType::Map(ref key, ref value) => match (&**key, &**value) {
                        (&FieldType::String, &FieldType::Int32) => (),
                        _ => panic!(
                            "Expecting Map<String, Int32> found Map<{:?}, {:?}>",
                            key, value
                        ),
                    },
                    ref f => panic!("Expecting map, got {:?}", f),
                }
            } else {
                panic!("Could not parse map message");
            }
            assert_desc(msg)?;
            Ok(())
        })
    }

    #[test]
    fn test_oneof() {
        test_syntaxes(move |syntax: Syntax| -> Result<(), &str> {
            let msg = r#"message A
            {
                optional int32 a1 = 1;
                oneof a_oneof {
                    string a2 = 2;
                    int32 a3 = 3;
                    bytes a4 = 4;
                }
                repeated bool a5 = 5;
            }"#;

            let (_, mess) = message(syntax)(msg).expect("valid parse");
            result_assert_eq(1, mess.oneofs.len(), None)?;
            result_assert_eq(3, mess.oneofs[0].fields.len(), None)?;
            assert_desc(msg)?;
            Ok(())
        });
    }

    #[test]
    fn test_reserved() {
        test_syntaxes(move |syntax: Syntax| -> Result<(), &str> {
            let msg = r#"message Sample {
                reserved 4, 15, 17 to 20, 30;
                reserved "foo", "bar";
                optional uint64 age =1;
                optional bytes name =2;
            }"#;

            let mess = message(syntax)(msg);
            if let ::nom::IResult::Ok((_, mess)) = mess {
                result_assert_eq(
                    vec![4..=4, 15..=15, 17..=20, 30..=30],
                    mess.reserved_nums,
                    None,
                )?;
                result_assert_eq(
                    vec!["foo".to_string(), "bar".to_string()],
                    mess.reserved_names,
                    None,
                )?;
                result_assert_eq(2, mess.fields.len(), None)?;
            } else {
                panic!("Could not parse reserved fields message");
            }
            assert_desc(msg)?;
            Ok(())
        });
    }

    #[test]
    fn test_multiple_reserved_statements_accumulate() {
        test_syntaxes(move |syntax: Syntax| -> Result<(), &str> {
            let msg = r#"message Sample {
                reserved 1, 2;
                reserved "foo";
                reserved 5 to 6;
                reserved "bar", "baz";
                optional uint64 age = 3;
            }"#;

            let (_, mess) = message(syntax)(msg).expect("valid parse");
            result_assert_eq(vec![1..=1, 2..=2, 5..=6], mess.reserved_nums, None)?;
            result_assert_eq(
                vec!["foo".to_string(), "bar".to_string(), "baz".to_string()],
                mess.reserved_names,
                None,
            )?;
            Ok(())
        });
    }

    #[test]
    fn test_enum_syntax_recorded() {
        for (syntax_str, syntax) in [("proto2", Syntax::Proto2), ("proto3", Syntax::Proto3)] {
            let msg = format!(
                r#"syntax = "{syntax_str}";
                enum Top {{ A = 0; }}
                message Outer {{
                    enum Nested {{ B = 0; }}
                }}"#
            );
            let (_, desc) = parse_file_descriptor(&msg).expect("valid parse");
            assert_eq!(desc.enums[0].syntax, syntax);
            assert_eq!(desc.messages[0].nested_enums[0].syntax, syntax);
        }
    }

    #[test]
    fn enum_comments() {
        test_syntaxes(move |_| -> Result<(), &str> {
            let msg = r#"enum Turn {
                UP = 0;
                // for what?
                // for what, you ask?
                DOWN = 1;
            }"#;
            let en = assert_complete(enumerator(msg))?;
            result_assert_eq(2, en.fields.len(), None)?;
            assert_desc(msg)?;
            Ok(())
        });
    }

    #[test]
    fn enum_semicolon() {
        let msg = r#"message Foo { enum Bar { BAZ = 1; }; Bar boop = 1; }"#;
        let desc = assert_desc(msg).unwrap();
        assert_eq!(1, desc.messages.len());
        assert_eq!(
            FieldType::MessageOrEnum("Bar".to_owned()),
            desc.messages[0].fields[0].typ
        );

        let msg2 = r#"
        message TestMessage {
            enum EnumWithSemicolon {
                val_1                     = 0;
                val_2                     = 1;
                val_3                     = 2;
            };
            enum EnumWithoutSemicolon {
                val_1                     = 0;
                val_2                     = 1;
                val_3                     = 2;
            }
            required EnumWithSemicolon       a    = 1;
            required EnumWithoutSemicolon    b    = 2;
            optional string                  c    = 3;
            optional uint32                  d    = 4;
        }
        "#;
        assert_desc(msg2).unwrap();
    }

    #[test]
    fn test_missing_tokens() {
        fn test_missing_tokens_message(syntax: Syntax) -> Result<(), &'static str> {
            /* Check that base case is actually correct before we start deleting tokens */
            result_assert(
                message(syntax)(
                    r#"message A {
                    optional int32 a = 1;
                }"#,
                )
                .is_ok(),
                None,
            )?;

            /* Empty message name */
            result_assert(
                message(syntax)(
                    r#"message {
                    optional int32 a = 1;
                }"#,
                )
                .is_err(),
                None,
            )?;

            /* Empty message field name */
            result_assert(
                message(syntax)(
                    r#"message A {
                    optional int32 = 1;
                }"#,
                )
                .is_err(),
                None,
            )?;

            /* Empty message field type */
            result_assert(
                message(syntax)(
                    r#"message A {
                    optional a = 1;
                }"#,
                )
                .is_err(),
                None,
            )?;

            /* Empty message field number */
            result_assert(
                message(syntax)(
                    r#"message A {
                    optional int32 a = ;
                }"#,
                )
                .is_err(),
                None,
            )?;

            Ok(())
        }

        fn test_missing_tokens_enum() -> Result<(), &'static str> {
            /* Check that base case is actually correct before we start deleting tokens */
            result_assert(
                enumerator(
                    r#"enum A {
                    FIELD_A = 0;
                }"#,
                )
                .is_ok(),
                None,
            )?;

            /* Empty enum name */
            result_assert(
                enumerator(
                    r#"enum {
                    FIELD_A = 0;
                }"#,
                )
                .is_err(),
                None,
            )?;

            /* Empty enum field name */
            result_assert(
                enumerator(
                    r#"enum A {
                    = 0;
                }"#,
                )
                .is_err(),
                None,
            )?;

            /* Empty enum field number */
            result_assert(
                enumerator(
                    r#"enum A {
                    FIELD_A = ;
                }"#,
                )
                .is_err(),
                None,
            )?;

            Ok(())
        }

        fn test_missing_tokens_one_of(syntax: Syntax) -> Result<(), &'static str> {
            /* Check that base case is actually correct before we start deleting tokens */
            result_assert(
                one_of(syntax)(
                    r#"oneof a {
                    int32 field_a = 0;
                }"#,
                )
                .is_ok(),
                None,
            )?;

            /* Empty oneof name */
            result_assert(
                one_of(syntax)(
                    r#"oneof {
                    int32 field_a = 0;
                }"#,
                )
                .is_err(),
                None,
            )?;

            /* Empty oneof field name */
            result_assert(
                one_of(syntax)(
                    r#"oneof a {
                    int32 = 0;
                }"#,
                )
                .is_err(),
                None,
            )?;
            /* Empty oneof field type */
            result_assert(
                one_of(syntax)(
                    r#"oneof a {
                    field_a = 0;
                }"#,
                )
                .is_err(),
                None,
            )?;
            /* Empty oneof field number */
            result_assert(
                one_of(syntax)(
                    r#"oneof a {
                    int32 field_a = ;
                }"#,
                )
                .is_err(),
                None,
            )?;

            Ok(())
        }

        // remember to actually call the test functions!
        test_syntaxes(move |syntax: Syntax| -> Result<(), &str> {
            test_missing_tokens_message(syntax)?;
            test_missing_tokens_enum()?;
            test_missing_tokens_one_of(syntax)?;

            Ok(())
        });
    }

    #[test]
    fn test_word_and_qualifiable_names() {
        fn assert_qualifiable_name_but_not_word(str_to_parse: &str, qualifiable_name_res: &str) {
            assert!(word(str_to_parse).is_err());
            assert_eq!(
                qualifiable_name_res,
                qualifiable_name(str_to_parse).unwrap().1
            );
        }

        fn assert_both_ok_same_res(str_to_parse: &str, res: &str) {
            assert_eq!(res, word(str_to_parse).unwrap().1);
            assert_eq!(res, qualifiable_name(str_to_parse).unwrap().1);
        }

        fn assert_both_ok_different_res(
            str_to_parse: &str,
            word_res: &str,
            qualifiable_name_res: &str,
        ) {
            assert_eq!(word_res, word(str_to_parse).unwrap().1);
            assert_eq!(
                qualifiable_name_res,
                qualifiable_name(str_to_parse).unwrap().1
            );
        }

        fn assert_both_err(s: &str) {
            assert!(word(s).is_err());
            assert!(qualifiable_name(s).is_err());
        }

        assert_both_ok_same_res("_a@", "_a");
        assert_both_ok_same_res("a_@", "a_");
        assert_both_ok_same_res("TestTypesRepeatedPacked", "TestTypesRepeatedPacked");
        assert_both_ok_same_res("_TestTypes_Repeated_Packed", "_TestTypes_Repeated_Packed");
        assert_both_ok_same_res(
            "____TestTypes__Repeated_Packed",
            "____TestTypes__Repeated_Packed",
        );
        assert_both_ok_same_res("TestTypesRepeatedPacked_", "TestTypesRepeatedPacked_");
        assert_both_ok_same_res("TestTypesRepeatedPacked____", "TestTypesRepeatedPacked____");
        assert_both_ok_same_res("______", "______");
        assert_both_ok_same_res("_1a.._2a@", "_1a");

        assert_both_err("");
        assert_both_err("@_a1");
        assert_both_err("123a");
        assert_both_err("1TestTypesRepeatedPacked");
        assert_both_err(".1TestTypesRepeatedPacked");
        assert_both_err(".1TestTypesRepeatedPacked_2hello");
        assert_both_err("1_1a._2a@");

        assert_qualifiable_name_but_not_word("._1a", "._1a");
        assert_qualifiable_name_but_not_word("._a@", "._a");
        assert_qualifiable_name_but_not_word("._1a.2_2a@", "._1a");
        assert_qualifiable_name_but_not_word(".Test1._Test2.3Test3.Test4@", ".Test1._Test2");
        assert_qualifiable_name_but_not_word("._1a._2a@", "._1a._2a");

        assert_both_ok_different_res("_1a._2a@", "_1a", "_1a._2a");
        assert_both_ok_different_res("Test1.Test2@", "Test1", "Test1.Test2");
        assert_both_ok_different_res("Test1._Test2.3Test3.Test4@", "Test1", "Test1._Test2");
    }

    #[test]
    fn test_which_names_can_be_qualified() {
        fn test_which_names_can_be_qualified_message(syntax: Syntax) -> Result<(), &'static str> {
            /* Check that base case is actually correct before we start qualifying names */
            result_assert(
                message(syntax)(
                    r#"message A {
                    optional int32 a = 1;
                }"#,
                )
                .is_ok(),
                None,
            )?;

            /* Message field types CAN be qualified */
            result_assert(
                message(syntax)(
                    r#"message A {
                    optional Qualified.Name a = 1;
                }"#,
                )
                .is_ok(),
                None,
            )?;

            /* Message names CANNOT be qualified */
            result_assert(
                message(syntax)(
                    r#"message Qualified.Name {
                    optional int32 a = 1;
                }"#,
                )
                .is_err(),
                None,
            )?;

            /* Message field names CANNOT be qualified */
            result_assert(
                message(syntax)(
                    r#"message A {
                    optional int32 qualified.name = 1;
                }"#,
                )
                .is_err(),
                None,
            )?;

            Ok(())
        }

        fn test_which_names_can_be_qualified_enum() -> Result<(), &'static str> {
            /* Check that base case is actually correct before we start qualifying names */
            result_assert(
                enumerator(
                    r#"enum A {
                    enum_field = 0;
                }"#,
                )
                .is_ok(),
                None,
            )?;

            /* Enum names CANNOT be qualified */
            result_assert(
                enumerator(
                    r#"enum Qualified.Name {
                    enum_field = 0;
                }"#,
                )
                .is_err(),
                None,
            )?;

            /* Enum field names CANNOT be qualified */
            result_assert(
                enumerator(
                    r#"enum A {
                    QUALIFIED.NAME = 0;
                }"#,
                )
                .is_err(),
                None,
            )?;

            Ok(())
        }

        fn test_which_names_can_be_qualified_oneof(syntax: Syntax) -> Result<(), &'static str> {
            /* Check that base case is actually correct before we start qualifying names */
            result_assert(
                one_of(syntax)(
                    r#"oneof a {
                    int32 field_name = 1;
                }"#,
                )
                .is_ok(),
                None,
            )?;

            /* Oneof field types CAN be qualified */
            result_assert(
                one_of(syntax)(
                    r#"oneof a {
                    Qualified.Name field_name = 1;
                }"#,
                )
                .is_ok(),
                None,
            )?;

            /* Oneof names CANNOT be qualified */
            result_assert(
                one_of(syntax)(
                    r#"oneof qualified.name {
                    int32 field_name = 1;
                }"#,
                )
                .is_err(),
                None,
            )?;

            /* Oneof field names CANNOT be qualified */
            result_assert(
                one_of(syntax)(
                    r#"oneof a {
                    int32 qualified.name = 1;
                }"#,
                )
                .is_err(),
                None,
            )?;

            Ok(())
        }

        // remember to actually call the test functions!
        test_syntaxes(move |syntax: Syntax| -> Result<(), &str> {
            test_which_names_can_be_qualified_message(syntax)?;
            test_which_names_can_be_qualified_enum()?;
            test_which_names_can_be_qualified_oneof(syntax)?;

            Ok(())
        });
    }

    #[test]
    fn enum_negative_values() {
        let e = enumerator(
            r#"enum Signed {
                ZERO = 0;
                MINUS_ONE = -1;
                HEX = 0x10;
                MINUS_HEX = -0x10;
                MIN = -2147483648;
                MIN_HEX = -0x80000000;
                MAX = 2147483647;
            }"#,
        )
        .unwrap()
        .1;
        assert_eq!(
            e.fields,
            vec![
                ("ZERO".to_string(), 0),
                ("MINUS_ONE".to_string(), -1),
                ("HEX".to_string(), 16),
                ("MINUS_HEX".to_string(), -16),
                ("MIN".to_string(), i32::MIN),
                ("MIN_HEX".to_string(), i32::MIN),
                ("MAX".to_string(), i32::MAX),
            ]
        );
    }

    #[test]
    fn enum_value_out_of_range_rejected() {
        assert!(enumerator("enum E { TOO_BIG = 2147483648; }").is_err());
        assert!(enumerator("enum E { TOO_SMALL = -2147483649; }").is_err());
    }

    #[test]
    fn enum_deprecated() {
        let e = enumerator(
            r#"enum Reason {
                HELLO                               = 0;

                SOME_FIELD                          = 1;

                SOME_OTHER_FIELD                    = 2;
                BLA_BLA_BLA                         = 3;
                THING                               = 9;    // comment
                OTHER_THING                         = 10;   // comment & comment
                ANOTHER_THING                       = 11;
                AGAIN_A_THING                       = 12;
                THINGY                              = 13;
                THINGYTHINGY                        = 14; // comment
                // comment
                THINGYTHINGYTHINGY                  = 15 [deprecated=true];    // comment
                THINGYTHINGYTHINGYTHINGY            = 16;
                THINGYTHINGYTHINGYTHINGYTHINGY      = 17;
                BLAB                                = 34;
                BLABBLAB                            = 35;   // comment
                BLABBLABBLAB                        = 36 [deprecated=true];   // comment
                BLABBLABBLABBLAB                    = 37;   // comment

                BLABBLABBLABBLABBLAB                = 100;
                HA                                  = 101;
                HAHA                                = 102 [deprecated=true];
                HAHAHA                              = 103;
                HAHAHAHA                            = 104 [deprecated=true];
                HAHAHAHAHA                          = 105 [deprecated=true];
            }"#,
        );
        assert!(e.is_ok());
    }

    #[test]
    fn test_rpc_service_parsing() {
        // Test RPC function declaration with semicolon terminator
        let input = r#"rpc SayHello (HelloRequest) returns (HelloReply);"#;
        let result = rpc_function_declaration(input);
        assert!(result.is_ok());

        // Test RPC function declaration with empty body
        let input = r#"rpc SayHello (HelloRequest) returns (HelloReply) {}"#;
        let result = rpc_function_declaration(input);
        assert!(result.is_ok());

        // Test RPC function declaration with options in body
        let input = r#"rpc SayHello (HelloRequest) returns (HelloReply) {
            option deprecated = true;
        }"#;
        let result = rpc_function_declaration(input);
        assert!(result.is_ok());

        // Test full service block
        let input = r#"service Greeter {
            rpc SayHello (HelloRequest) returns (HelloReply);
            rpc SayGoodbye (GoodbyeRequest) returns (GoodbyeReply) {}
        }"#;
        let result = rpc_service(input);
        assert!(result.is_ok());
    }

    #[test]
    fn test_field_options_packed() {
        // Test explicit packed option
        let input = r#"message Test {
            repeated int32 values = 1 [packed=true];
        }"#;
        let result = message(Syntax::Proto3)(input);
        assert!(result.is_ok());
        let (_, msg) = result.unwrap();
        assert_eq!(msg.fields[0].packed, Some(true));

        // Test packed=false
        let input = r#"message Test {
            repeated int32 values = 1 [packed=false];
        }"#;
        let result = message(Syntax::Proto3)(input);
        assert!(result.is_ok());
        let (_, msg) = result.unwrap();
        assert_eq!(msg.fields[0].packed, Some(false));
    }

    #[test]
    fn test_proto2_default_values() {
        // Test proto2 default value for string (with quotes)
        let input = r#"message Test {
            optional string name = 1 [default="hello"];
        }"#;
        let result = message(Syntax::Proto2)(input);
        assert!(result.is_ok());
        let (_, msg) = result.unwrap();
        assert_eq!(msg.fields[0].default, Some("hello".to_string()));

        // Test proto2 default value for int
        let input = r#"message Test {
            optional int32 count = 1 [default=42];
        }"#;
        let result = message(Syntax::Proto2)(input);
        assert!(result.is_ok());
        let (_, msg) = result.unwrap();
        assert_eq!(msg.fields[0].default, Some("42".to_string()));

        // Test proto2 default value with single quotes
        let input = r#"message Test {
            optional string name = 1 [default='world'];
        }"#;
        let result = message(Syntax::Proto2)(input);
        assert!(result.is_ok());
        let (_, msg) = result.unwrap();
        assert_eq!(msg.fields[0].default, Some("world".to_string()));
    }

    #[test]
    fn test_proto3_default_frequency() {
        // Test proto3 field without explicit frequency modifier
        let input = r#"message Test {
            int32 value = 1;
        }"#;
        let result = message(Syntax::Proto3)(input);
        assert!(result.is_ok());
        let (_, msg) = result.unwrap();
        assert!(matches!(
            msg.fields[0].frequency,
            Frequency::Proto3Frequency(Proto3Frequency::Default)
        ));
    }

    #[test]
    fn test_proto3_required_field() {
        // Proto3 'required' is deprecated but should still parse as optional
        // Note: This tests that the parser handles proto3 required fields gracefully
        let input = r#"message Test {
            required int32 value = 1;
        }"#;
        let result = message(Syntax::Proto3)(input);
        assert!(result.is_ok());
        let (_, msg) = result.unwrap();
        // Proto3 required fields are treated as optional
        assert!(matches!(
            msg.fields[0].frequency,
            Frequency::Proto3Frequency(Proto3Frequency::Optional)
        ));
    }

    #[test]
    fn test_int_lit() {
        assert_eq!(int_lit("0x1A"), Ok(("", 0x1A)));
        assert_eq!(int_lit("0XdeadBEEF"), Ok(("", 0xDEADBEEF)));
        assert_eq!(int_lit("0"), Ok(("", 0)));
        assert_eq!(int_lit("42;"), Ok((";", 42)));
        // A leading zero means octal, as in protoc.
        assert_eq!(int_lit("017"), Ok(("", 0o17)));
        assert_eq!(int_lit("00"), Ok(("", 0)));
        assert!(int_lit("08").is_err());
        // Numbers can't run into identifiers or be the start of a float.
        assert!(int_lit("0x").is_err());
        assert!(int_lit("12abc").is_err());
        assert!(int_lit("1.5").is_err());
    }

    #[test]
    fn test_signed_int_lit() {
        assert_eq!(signed_int_lit("-0xFF"), Ok(("", -255)));
        assert_eq!(signed_int_lit("- 010"), Ok(("", -8)));
        assert_eq!(signed_int_lit("7"), Ok(("", 7)));
    }

    #[test]
    fn test_block_comment() {
        let (rem, _) = block_comment("/* this is a comment */").unwrap();
        assert_eq!(rem, "");

        let (rem, _) = block_comment("/* multi\nline\ncomment */rest").unwrap();
        assert_eq!(rem, "rest");
    }

    #[test]
    fn test_block_comment_in_message() {
        let msg = r#"message Test {
            /* field comment */
            int32 value = 1;
        }"#;
        let result = message(Syntax::Proto3)(msg);
        assert!(result.is_ok());
        let (_, msg) = result.unwrap();
        assert_eq!(msg.fields.len(), 1);
        assert_eq!(msg.fields[0].name, "value");
    }

    #[test]
    fn test_mixed_comments() {
        let msg = r#"message Test {
            // line comment
            /* block comment */
            int32 a = 1;
            /* another */ int32 b = 2; // trailing
        }"#;
        let result = message(Syntax::Proto3)(msg);
        assert!(result.is_ok());
        let (_, msg) = result.unwrap();
        assert_eq!(msg.fields.len(), 2);
    }

    #[test]
    fn test_option_name_simple() {
        // Simple identifier
        let (rem, key) = option_name("packed").unwrap();
        assert_eq!(rem, "");
        assert_eq!(key, "packed");
    }

    #[test]
    fn test_option_name_qualified() {
        // Qualified name (dotted)
        let (rem, key) = option_name("json_name").unwrap();
        assert_eq!(rem, "");
        assert_eq!(key, "json_name");
    }

    #[test]
    fn test_option_name_extension() {
        // Parenthesized extension option
        let (rem, key) = option_name("(gogoproto.nullable)").unwrap();
        assert_eq!(rem, "");
        assert_eq!(key, "(gogoproto.nullable)");

        // Another extension format
        let (rem, key) = option_name("(custom.option)=").unwrap();
        assert_eq!(rem, "=");
        assert_eq!(key, "(custom.option)");
    }

    #[test]
    fn test_option_list_simple() {
        let (rem, list) = option_list("[packed=true]").unwrap();
        let [(key, val)] = list[..] else {
            panic!("expected a single option, got {list:?}")
        };
        assert_eq!(rem, "");
        assert_eq!(key, "packed");
        assert_eq!(val, "true");
    }

    #[test]
    fn test_option_list_extension() {
        let (rem, list) = option_list("[(gogoproto.nullable) = false]").unwrap();
        let [(key, val)] = list[..] else {
            panic!("expected a single option, got {list:?}")
        };
        assert_eq!(rem, "");
        assert_eq!(key, "(gogoproto.nullable)");
        assert_eq!(val, "false");
    }

    #[test]
    fn test_field_with_extension_option() {
        let msg = r#"message Test {
            repeated int32 values = 1 [(gogoproto.nullable) = false];
        }"#;
        let result = message(Syntax::Proto3)(msg);
        assert!(result.is_ok());
        let (_, msg) = result.unwrap();
        assert_eq!(msg.fields.len(), 1);
        assert_eq!(msg.fields[0].name, "values");
    }

    #[test]
    fn test_field_with_multiple_options() {
        let msg = r#"message Test {
            repeated int32 values = 1 [packed=true][(gogoproto.nullable) = false];
        }"#;
        let result = message(Syntax::Proto3)(msg);
        assert!(result.is_ok());
        let (_, msg) = result.unwrap();
        assert_eq!(msg.fields.len(), 1);
        assert_eq!(msg.fields[0].packed, Some(true));
    }

    fn parse_field(syntax: Syntax, field: &str) -> Result<Field, String> {
        let input = format!("message Test {{ {field} }}");
        match message(syntax)(&input) {
            Ok((rem, mut msg)) if rem.is_empty() && msg.fields.len() == 1 => {
                Ok(msg.fields.remove(0))
            }
            Ok((rem, msg)) => Err(format!("unexpected parse: rem={rem:?}, msg={msg:?}")),
            Err(e) => Err(format!("{e:?}")),
        }
    }

    #[test]
    fn test_option_list_comma_separated() {
        for (src, packed) in [
            (
                "repeated int32 a = 1 [packed = true, deprecated = true];",
                true,
            ),
            (
                "repeated int32 a = 1 [deprecated = true, packed = false];",
                false,
            ),
            ("repeated int32 a = 1 [deprecated=true,packed=true];", true),
            (
                "repeated int32 a = 1 [ deprecated = true ,\n packed = false ];",
                false,
            ),
            (
                "repeated int32 a = 1 [deprecated = true /* c */, // c\n packed = true];",
                true,
            ),
            (
                "repeated int32 a = 1 [deprecated = true][packed = false];",
                false,
            ),
            (
                "repeated int32 a = 1 [json_name = \"a\"] [packed = true] ;",
                true,
            ),
        ] {
            for syntax in [Syntax::Proto2, Syntax::Proto3] {
                let field = parse_field(syntax, src).unwrap_or_else(|e| panic!("{src}: {e}"));
                assert_eq!(field.packed, Some(packed), "{src}");
                assert_eq!(field.number, 1, "{src}");
            }
        }
    }

    #[test]
    fn test_option_list_string_values() {
        let (rem, list) = option_list(
            r#"[json_name = "a]b,c", (x) = 'it''s', (y) = "say \"hi]\"", (z) = 'q\'', packed = true]"#,
        )
        .unwrap();
        assert_eq!(rem, "");
        assert_eq!(
            list,
            vec![
                ("json_name", r#""a]b,c""#),
                ("(x)", "'it''s'"),
                ("(y)", r#""say \"hi]\"""#),
                ("(z)", r"'q\''"),
                ("packed", "true"),
            ]
        );

        // Adjacent string literals are a single constant.
        let (rem, list) = option_list(r#"[(x) = "a" 'b' "c", packed = false]"#).unwrap();
        assert_eq!(rem, "");
        assert_eq!(list, vec![("(x)", r#""a" 'b' "c""#), ("packed", "false")]);

        // An unterminated string is an error, not a panic.
        assert!(option_list(r#"[(x) = "abc]"#).is_err());
    }

    #[test]
    fn test_option_list_numeric_and_ident_values() {
        let (rem, list) = option_list(
            "[a = 1, b = -1, c = +2, d = 0x1F, e = -0X1f, f = 017, g = 1.5, h = -2.5e-3, \
             i = .5, j = 1e10, k = inf, l = -inf, m = nan, n = FOO_BAR, o = pkg.Enum.VALUE, \
             p = false]",
        )
        .unwrap();
        assert_eq!(rem, "");
        let vals: Vec<_> = list.iter().map(|&(_, v)| v).collect();
        assert_eq!(
            vals,
            vec![
                "1",
                "-1",
                "+2",
                "0x1F",
                "-0X1f",
                "017",
                "1.5",
                "-2.5e-3",
                ".5",
                "1e10",
                "inf",
                "-inf",
                "nan",
                "FOO_BAR",
                "pkg.Enum.VALUE",
                "false",
            ]
        );
    }

    #[test]
    fn test_option_list_aggregate_values() {
        let (rem, list) =
            option_list(r#"[(my.opt) = { a: 1 b: { c: "}{" } d: [1, 2] }, packed = true]"#)
                .unwrap();
        assert_eq!(rem, "");
        assert_eq!(
            list,
            vec![
                ("(my.opt)", r#"{ a: 1 b: { c: "}{" } d: [1, 2] }"#),
                ("packed", "true"),
            ]
        );

        let field = parse_field(
            Syntax::Proto2,
            "repeated int32 a = 1 [(my.opt) = { a: 1, b: ']' }, packed = true];",
        )
        .unwrap();
        assert_eq!(field.packed, Some(true));

        // Line comments inside an aggregate are skipped, so braces and quotes within them are not treated as syntax.
        let field = parse_field(
            Syntax::Proto2,
            "repeated int32 d = 4 [(agg) = { a: 1 // } it's a trick\n  b: 2 // \"\n }, packed = true];",
        )
        .unwrap();
        assert_eq!(field.packed, Some(true));

        // Unbalanced braces are an error.
        assert!(option_list("[(my.opt) = { a: { b: 1 }]").is_err());
    }

    #[test]
    fn test_option_name_forms() {
        for name in [
            "packed",
            "foo.bar",
            "(gogoproto.nullable)",
            "(.fully.qualified)",
            "(my.opt).field",
            "(my.opt).field.sub",
            "(a).(b.c)",
            "( spaced.ext )",
        ] {
            let (rem, got) = option_name(name).unwrap();
            assert_eq!(rem, "", "{name}");
            assert_eq!(got, name);
        }
        assert!(option_name("(unterminated").is_err());
        assert!(option_name("()").is_err());
        let (rem, got) = option_name("foo.").unwrap();
        assert_eq!((got, rem), ("foo", "."));
    }

    #[test]
    fn test_option_list_malformed() {
        for src in [
            "[]",
            "[packed]",
            "[packed = ]",
            "[packed = true,]",
            "[, packed = true]",
            "[packed = true deprecated = true]",
            "[packed = true",
            "[= true]",
        ] {
            assert!(option_list(src).is_err(), "{src} should not parse");
        }
    }

    #[test]
    fn test_packed_invalid_value_is_error() {
        for value in ["1", "yes", "\"true\"", "TRUE"] {
            let src = format!("repeated int32 a = 1 [deprecated = true, packed = {value}];");
            assert!(parse_field(Syntax::Proto2, &src).is_err(), "{src}");
        }

        let input = "syntax = \"proto2\";\nmessage M { repeated int32 a = 1 [packed = 1]; }";
        let err = parse_proto_file(input, Path::new("m.proto")).unwrap_err();
        assert_eq!(
            err.to_string(),
            "m.proto:2:13: invalid field 'a': packed option must be `true` or `false`"
        );
    }

    #[test]
    fn test_default_with_option_list() {
        let field = parse_field(
            Syntax::Proto2,
            r#"optional string s = 1 [deprecated = true, default = "a, b]", json_name = "s"];"#,
        )
        .unwrap();
        assert_eq!(field.default.as_deref(), Some("a, b]"));
        assert_eq!(field.packed, None);

        let field = parse_field(
            Syntax::Proto2,
            r#"optional string s = 1 [default = 'it\'s' "!"];"#,
        )
        .unwrap();
        assert_eq!(field.default.as_deref(), Some(r"it\'s!"));

        let field = parse_field(
            Syntax::Proto2,
            "optional int32 i = 1 [default = -42, deprecated = true];",
        )
        .unwrap();
        assert_eq!(field.default.as_deref(), Some("-42"));

        let field = parse_field(Syntax::Proto2, "optional double d = 1 [default = -inf];").unwrap();
        assert_eq!(field.default.as_deref(), Some("-inf"));

        let field = parse_field(Syntax::Proto2, "optional Kind k = 1 [default = KIND_A];").unwrap();
        assert_eq!(field.default.as_deref(), Some("KIND_A"));

        // Unquoted string defaults are rejected.
        assert!(parse_field(Syntax::Proto2, "optional string s = 1 [default = abc];").is_err());
    }

    #[test]
    fn test_enum_value_option_list() {
        let e = enumerator(
            r#"enum E {
                A = 0 [deprecated = true, (my.opt) = "x]"];
                B = 1 [(my.opt) = { a: 1 }];
                C = 2;
            }"#,
        )
        .unwrap()
        .1;
        assert_eq!(
            e.fields,
            vec![
                ("A".to_string(), 0),
                ("B".to_string(), 1),
                ("C".to_string(), 2)
            ]
        );
    }
    #[test]
    fn test_parses_every_conformance_proto() {
        fn visit(dir: &Path, files: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(&path, files);
                } else if path.extension().is_some_and(|e| e == "proto") {
                    files.push(path);
                }
            }
        }

        let Some(root) = crate::conformance_protos_dir() else {
            return;
        };
        let root = root.as_path();
        let mut files = Vec::new();
        visit(root, &mut files);
        assert!(files.len() > 40, "found only {} protos", files.len());
        for file in files {
            let content = std::fs::read_to_string(&file).unwrap();
            let result = parse_proto_file(&content, &file);
            if file.starts_with(root.join("unsupported")) {
                assert!(
                    matches!(result, Err(Error::Unsupported { .. })),
                    "{}: expected an unsupported feature error, got {result:?}",
                    file.display()
                );
            } else if let Err(e) = result {
                panic!("failed to parse {}: {e}", file.display());
            }
        }
    }

    #[test]
    fn test_scalar_keywords_need_a_word_boundary() {
        let msg = r#"syntax = "proto3";
            message M {
                int32Thing a = 1;
                stringValue b = 2;
                bytes_ c = 3;
                mapping d = 4;
                map<string, int64Value> e = 5;
                optionalThing f = 6;
                repeatedThing g = 7;
                int32 h = 8;
                int32/* comment */i = 9;
                streamFoo j = 10;
                messageFoo k = 11;
            }"#;
        let desc = assert_desc(msg).unwrap();
        let types: Vec<_> = desc.messages[0]
            .fields
            .iter()
            .map(|f| f.typ.clone())
            .collect();
        let named = |n: &str| FieldType::MessageOrEnum(n.to_string());
        assert_eq!(
            types,
            vec![
                named("int32Thing"),
                named("stringValue"),
                named("bytes_"),
                named("mapping"),
                FieldType::Map(Box::new(FieldType::String), Box::new(named("int64Value"))),
                named("optionalThing"),
                named("repeatedThing"),
                FieldType::Int32,
                FieldType::Int32,
                named("streamFoo"),
                named("messageFoo"),
            ]
        );
        // `optional` is still a label when followed by whitespace.
        assert!(matches!(
            desc.messages[0].fields[5].frequency,
            Frequency::Proto3Frequency(Proto3Frequency::Default)
        ));
    }

    #[test]
    fn test_maps_cannot_nest() {
        assert!(parse_field(Syntax::Proto3, "map<string, map<string, int32>> m = 1;").is_err());
    }

    #[test]
    fn test_qualified_names_allow_whitespace_around_dots() {
        let msg = r#"package a . b;
            message M {
                optional a . /* c */ b.M m = 1;
                optional .a.b . M n = 2 [(x . y).z = 1];
            }
            extend . google. // c
              protobuf . FieldOptions { optional int32 x = 50000; }"#;
        let desc = assert_desc(msg).unwrap();
        assert_eq!(desc.package, "a.b");
        assert_eq!(
            desc.messages[0].fields[0].typ,
            FieldType::MessageOrEnum("a.b.M".to_string())
        );
        assert_eq!(
            desc.messages[0].fields[1].typ,
            FieldType::MessageOrEnum(".a.b.M".to_string())
        );
    }

    #[test]
    fn test_string_literals() {
        assert_eq!(string_lit(r#""abc""#), Ok(("", "abc".to_string())));
        assert_eq!(string_lit("'abc'"), Ok(("", "abc".to_string())));
        assert_eq!(
            string_lit(r#"'it\'s' "a" /* c */ 'b'"#),
            Ok(("", "it'sab".to_string()))
        );
        assert_eq!(
            string_lit(r#""\a\b\f\n\r\t\v\\\'\"\?""#),
            Ok(("", "\x07\x08\x0c\n\r\t\x0b\\'\"?".to_string()))
        );
        assert_eq!(
            string_lit(r#""\101\x41\X4aé\U0001F600\0""#),
            Ok(("", "AAJé😀\0".to_string()))
        );
        // Escapes are decoded per literal, so an octal escape doesn't continue into the next literal.
        assert_eq!(string_lit(r#""\1" "2""#), Ok(("", "\u{1}2".to_string())));
        assert_eq!(string_lit(r#"'"' "'""#), Ok(("", "\"'".to_string())));
        assert!(string_lit(r#""\q""#).is_err());
        assert!(string_lit(r#""\x""#).is_err());
        assert!(string_lit(r#""\u12""#).is_err());
        assert!(string_lit(r#""\uD800""#).is_err());
        assert!(string_lit(r#""\777""#).is_err());
        // Escapes producing invalid UTF-8 are rejected.
        assert!(string_lit(r#""\377""#).is_err());
        assert!(string_lit("\"unterminated").is_err());
        assert!(string_lit("\"new\nline\"").is_err());
    }

    #[test]
    fn test_single_quoted_strings_everywhere() {
        let msg = r#"syntax = 'proto' "3";
            import 'a.proto';
            import public "b" '.proto';
            option java_package = 'com.example';
            message M {
                reserved 'a', "b" 'c';
                int32 x = 1 [json_name = 'X'];
            }"#;
        let desc = assert_desc(msg).unwrap();
        assert_eq!(desc.syntax, Syntax::Proto3);
        assert_eq!(
            desc.import_paths,
            vec![PathBuf::from("a.proto"), PathBuf::from("b.proto")]
        );
        assert_eq!(
            desc.messages[0].reserved_names,
            vec!["a".to_string(), "bc".to_string()]
        );
    }

    #[test]
    fn test_import_public_and_weak() {
        let msg = r#"import public "a.proto";
            import weak 'b.proto';
            import"c.proto";
            import /* c */ public/* c */"d.proto";
            message publicThing {}"#;
        let desc = assert_desc(msg).unwrap();
        assert_eq!(
            desc.import_paths,
            ["a.proto", "b.proto", "c.proto", "d.proto"]
                .map(PathBuf::from)
                .to_vec()
        );
        // A file named like the modifiers is still a plain import.
        let desc = assert_desc(r#"import "public"; import "weak";"#).unwrap();
        assert_eq!(
            desc.import_paths,
            vec![PathBuf::from("public"), PathBuf::from("weak")]
        );
    }

    #[test]
    fn test_reserved_ranges() {
        let msg = r#"message M {
                reserved 1, 0x10 to 0x12, 010, 100 to max;
                reserved 2 to 2;
            }
            enum E {
                ZERO = 0;
                reserved -10 to -5, -1, 0x100 to max;
                reserved 'A', "B";
                reserved 50;
            }"#;
        let desc = assert_desc(msg).unwrap();
        assert_eq!(
            desc.messages[0].reserved_nums,
            vec![1..=1, 16..=18, 8..=8, 100..=MAX_FIELD_NUMBER, 2..=2]
        );
        let e = &desc.enums[0];
        assert_eq!(e.fields, vec![("ZERO".to_string(), 0)]);
        assert_eq!(
            e.reserved_nums,
            vec![-10..=-5, -1..=-1, 256..=i32::MAX, 50..=50]
        );
        assert_eq!(e.reserved_names, vec!["A".to_string(), "B".to_string()]);
    }

    #[test]
    fn test_reserved_errors() {
        let err = |input: &str| match parse_proto_file(input, Path::new("t.proto")) {
            Err(Error::Parse { message, .. }) => message,
            other => panic!("expected a parse error, got {other:?}"),
        };
        assert!(err("message M { reserved 5 to 1; }").contains("the end is before the start"));
        assert!(err("message M { reserved 0; }").contains("must be between 1 and 536870911"));
        assert!(err("message M { reserved 536870912; }").contains("must be between"));
        assert!(err("message M { reserved -1; }").contains("must be between"));
        assert!(err("enum E { A = 0; reserved 2147483648; }").contains("must be between"));
        assert!(err("enum E { A = 0; reserved -2147483649; }").contains("must be between"));
        assert_eq!(
            err("message M { reserved 1, \"a\"; }"),
            "expected `,` or `;`, found `,`"
        );
        assert_eq!(
            err("message M { reserved 1 to; }"),
            "expected a number or `max`, found `;`"
        );
        assert_eq!(
            err("message M { reserved; }"),
            "expected reserved numbers or names, found `;`"
        );
    }

    #[test]
    fn test_extensions_and_extend() {
        let msg = r#"syntax = "proto2";
            message M {
                extensions 100;
                extensions 200 to 299, 300 [(x) = { a: 1 }, verification = UNVERIFIED];
                extensions 1000 to max;
                optional int32 a = 1;
                extend M {
                    optional int32 b = 100 [(c) = "}"];
                    repeated M c = 200;
                }
            }
            extend M { optional string d = 201 [default = "}"]; };
            extend .google.protobuf.FieldOptions {}"#;
        let desc = assert_desc(msg).unwrap();
        assert_eq!(desc.messages.len(), 1);
        // Extension fields aren't fields of the message.
        assert_eq!(desc.messages[0].fields.len(), 1);
    }

    #[test]
    fn test_option_statements_with_aggregate_values() {
        let msg = r#"syntax = "proto3";
            option (file_opt) = { a: 1; b: "x;}" c: 'y;' d { e: [1, 2] } f: < g: 1 > /* } */ };
            option (a.b).c.(d.e) = -inf;
            option optimize_for = SPEED;
            option (x) = 1.5e10;
            option (y) = 0x1F;
            option (z) = "a" 'b';
            message M {
                option (msg_opt) = { a: 1 };
                int32 a = 1;
                oneof o {
                    option (oneof_opt) = { a: 1 };
                    int32 b = 2;
                }
            }
            enum E {
                option (enum_opt) = { a: 1 };
                A = 0;
            }"#;
        let desc = assert_desc(msg).unwrap();
        assert_eq!(desc.messages[0].fields.len(), 1);
        assert_eq!(desc.messages[0].oneofs[0].fields.len(), 1);
        assert_eq!(desc.enums[0].fields.len(), 1);

        // Malformed option statements are errors.
        assert!(parse_file_descriptor("option = 1;").is_err());
        assert!(parse_file_descriptor("option a = { b: 1;").is_err());
        assert!(parse_file_descriptor("option a = 1").is_err());
    }

    #[test]
    fn test_allow_alias_must_be_a_bool() {
        let input = "enum E { option allow_alias = 1; A = 0; }";
        match parse_proto_file(input, Path::new("t.proto")) {
            Err(Error::Parse { message, .. }) => {
                assert_eq!(
                    message,
                    "the `allow_alias` option must be `true` or `false`"
                )
            }
            other => panic!("expected a parse error, got {other:?}"),
        }
    }

    #[test]
    fn test_empty_statements() {
        let msg = r#";
            syntax = "proto3";;
            message M { ; int32 a = 1; ; oneof o { ; int32 b = 2; } }
            enum E { ; A = 0; ; }
            service S { ; rpc F (M) returns (M) { ; } ; }"#;
        let desc = assert_desc(msg).unwrap();
        assert_eq!(desc.messages[0].fields.len(), 1);
        assert_eq!(desc.enums[0].fields.len(), 1);
    }

    #[test]
    fn test_rpc_qualified_and_streaming_types() {
        for rpc in [
            "rpc F (.a.b.Req) returns (a.b.Resp);",
            "rpc F (stream Req) returns (stream Resp);",
            "rpc F(stream .a.Req)returns(stream a . Resp){}",
            "rpc F (stream/* c */Req) returns (Resp) { option deprecated = true; option (a.b) = { c: 1 }; }",
            // A type named `stream` (or starting with it) isn't a streaming modifier.
            "rpc F (stream) returns (streamed);",
            "rpc F (stream.Req) returns (stream stream);",
        ] {
            assert_complete(rpc_function_declaration(rpc))
                .unwrap_or_else(|e| panic!("failed to parse `{rpc}`: {e}"));
        }
        assert!(rpc_function_declaration("rpc F (stream stream Req) returns (Resp);").is_err());
        assert!(rpc_function_declaration("rpc F (Req) returns (Resp)").is_err());
    }

    #[test]
    fn test_files_without_messages_or_enums() {
        for msg in [
            "",
            "// just a comment\n",
            r#"syntax = "proto3";"#,
            r#"syntax = "proto3"; package a.b; import "x.proto"; option java_package = "x";"#,
            r#"syntax = "proto3";
               service S { rpc F (a.Req) returns (stream a.Resp); }"#,
            r#"syntax = "proto2"; import "google/protobuf/descriptor.proto";
               extend google.protobuf.FieldOptions { optional bool x = 50000; }"#,
        ] {
            let desc = assert_desc(msg).unwrap();
            assert!(desc.messages.is_empty() && desc.enums.is_empty());
        }
    }

    #[test]
    fn test_octal_and_hex_field_numbers() {
        let field = parse_field(Syntax::Proto3, "int32 a = 010;").unwrap();
        assert_eq!(field.number, 8);
        let field = parse_field(Syntax::Proto3, "int32 a = 0X1f;").unwrap();
        assert_eq!(field.number, 31);
        assert!(parse_field(Syntax::Proto3, "int32 a = 09;").is_err());
        assert!(parse_field(Syntax::Proto3, "int32 a = -1;").is_err());
        assert!(parse_field(Syntax::Proto3, "int32 a = 1.5;").is_err());
    }

    #[test]
    fn test_enum_value_forms() {
        let e = enumerator(
            r#"enum E {
                A = 0;
                B = - 1;
                C = 0X7fffffff;
                D = -0x80000000;
                E = 017;
                F = -010 [deprecated = true, (my.opt) = "x", (other).sub = { a: 1 }];
                option = 7;
                reserved = 8;
            }"#,
        )
        .unwrap()
        .1;
        assert_eq!(
            e.fields,
            vec![
                ("A".to_string(), 0),
                ("B".to_string(), -1),
                ("C".to_string(), i32::MAX),
                ("D".to_string(), i32::MIN),
                ("E".to_string(), 15),
                ("F".to_string(), -8),
                ("option".to_string(), 7),
                ("reserved".to_string(), 8),
            ]
        );
        assert!(enumerator("enum E { A = 0x80000000; }").is_err());
        assert!(enumerator("enum E { A = -0x80000001; }").is_err());
    }

    #[test]
    fn test_messages_nested_too_deeply() {
        let nested = |depth: usize| "message A {".repeat(depth) + &"}".repeat(depth);
        assert_desc(&nested(MAX_MESSAGE_DEPTH)).unwrap();
        match parse_proto_file(&nested(MAX_MESSAGE_DEPTH + 1), Path::new("t.proto")) {
            Err(Error::Parse { message, .. }) => {
                assert!(message.contains("nested too deeply"), "{message}")
            }
            other => panic!("expected a parse error, got {other:?}"),
        }
        // Much deeper nesting is rejected without overflowing the stack.
        assert!(parse_file_descriptor(&nested(100_000)).is_err());
    }

    #[test]
    fn test_aggregates_nested_too_deeply() {
        let nested = |depth: usize| {
            format!(
                "option (a) = {}1{};",
                "{a:".repeat(depth),
                "}".repeat(depth)
            )
        };
        assert_desc(&nested(MAX_AGGREGATE_DEPTH)).unwrap();
        match parse_proto_file(&nested(MAX_AGGREGATE_DEPTH + 1), Path::new("t.proto")) {
            Err(Error::Parse { message, .. }) => {
                assert!(message.contains("nested too deeply"), "{message}")
            }
            other => panic!("expected a parse error, got {other:?}"),
        }
        assert!(parse_file_descriptor(&nested(100_000)).is_err());
    }
}

#[cfg(test)]
mod error_location_tests {
    use std::path::{Path, PathBuf};

    use super::parse_proto_file;
    use crate::errors::Error;

    /// Parses `input` (as `test.proto`), which must fail, returning the error's line, column, and message.
    fn parse_err(input: &str) -> (usize, usize, String) {
        match parse_proto_file(input, Path::new("test.proto")) {
            Err(Error::Parse {
                file,
                line,
                column,
                message,
            }) => {
                assert_eq!(file, PathBuf::from("test.proto"));
                (line, column, message)
            }
            Err(other) => panic!("expected a parse error, got: {other}"),
            Ok(_) => panic!("expected a parse error for:\n{input}"),
        }
    }

    #[test]
    fn missing_field_number() {
        let input = "syntax = \"proto3\";\n\nmessage Foo {\n  int32 a = ;\n}\n";
        assert_eq!(
            parse_err(input),
            (4, 13, "expected a field number, found `;`".to_string())
        );
    }

    #[test]
    fn missing_semicolon_after_field() {
        let input = "syntax = \"proto3\";\nmessage Foo {\n  int32 a = 1\n  int32 b = 2;\n}\n";
        assert_eq!(
            parse_err(input),
            (4, 3, "expected `;`, found `int32`".to_string())
        );
    }

    #[test]
    fn missing_closing_brace() {
        let input = "syntax = \"proto3\";\nmessage Foo {\n  int32 a = 1;\n";
        assert_eq!(
            parse_err(input),
            (
                4,
                1,
                "expected a field, nested definition, or `}`, found end of file".to_string()
            )
        );
    }

    #[test]
    fn garbage_inside_nested_message() {
        // The error is reported inside the nested message, not at the start of the outer one.
        let input = "message Outer {\n  message Inner {\n    int32 a = 1;\n    %%%\n  }\n}\n";
        assert_eq!(
            parse_err(input),
            (
                4,
                5,
                "expected a field, nested definition, or `}`, found `%`".to_string()
            )
        );
    }

    #[test]
    fn missing_message_name() {
        assert_eq!(
            parse_err("message {\n}\n"),
            (1, 9, "expected a message name, found `{`".to_string())
        );
    }

    #[test]
    fn bad_enum_value() {
        let input = "syntax = \"proto3\";\nenum Color {\n  RED = 0;\n  GREEN = green;\n}\n";
        assert_eq!(
            parse_err(input),
            (
                4,
                11,
                "expected an enum value number, found `green`".to_string()
            )
        );
    }

    #[test]
    fn unknown_syntax() {
        assert_eq!(
            parse_err("// leading comment\nsyntax = \"proto4\";\n"),
            (
                2,
                10,
                "unknown syntax \"proto4\", expected \"proto2\" or \"proto3\"".to_string()
            )
        );
        assert_eq!(
            parse_err("syntax = proto3;\n"),
            (
                1,
                10,
                "expected `\"proto2\"` or `\"proto3\"`, found `proto3`".to_string()
            )
        );
    }

    #[test]
    fn unterminated_option_list() {
        let input = "message Foo {\n  repeated int32 a = 1 [packed = true;\n}\n";
        assert_eq!(
            parse_err(input),
            (2, 38, "expected `,` or `]`, found `;`".to_string())
        );
    }

    #[test]
    fn bad_oneof() {
        let input = "message Foo {\n  oneof choice {\n    string a = 1;\n    int32 = 2;\n  }\n}\n";
        assert_eq!(
            parse_err(input),
            (4, 5, "expected a field or `}`, found `int32`".to_string())
        );
    }

    #[test]
    fn bad_rpc() {
        let input = "service Greeter {\n  rpc SayHello(Request) return (Reply);\n}\n";
        assert_eq!(
            parse_err(input),
            (2, 25, "expected `returns`, found `return`".to_string())
        );
    }

    #[test]
    fn unquoted_import() {
        assert_eq!(
            parse_err("import other.proto;\n"),
            (
                1,
                8,
                "expected a quoted file path, found `other`".to_string()
            )
        );
    }

    #[test]
    fn unknown_top_level_statement() {
        let input = "syntax = \"proto3\";\n\nmessage Foo {}\n\nmesage Bar {}\n";
        let (line, column, message) = parse_err(input);
        assert_eq!((line, column), (5, 1));
        assert!(message.ends_with("found `mesage`"), "{message}");
    }

    #[test]
    fn field_number_overflow() {
        let input = "message Foo {\n  int32 a = 99999999999;\n}\n";
        let (line, column, message) = parse_err(input);
        assert_eq!((line, column), (2, 13));
        assert!(message.starts_with("invalid number: "), "{message}");
    }

    #[test]
    fn columns_count_characters_not_bytes() {
        // The comment contains multi-byte characters before the error on the same line.
        let input = "message Foo { /* héllo wörld */ int32 a = x; }\n";
        assert_eq!(
            parse_err(input),
            (1, 43, "expected a field number, found `x`".to_string())
        );
    }

    #[test]
    fn options_in_messages_are_not_mistaken_for_fields() {
        let input = "syntax = \"proto3\";\nmessage Foo {\n  option deprecated = true;\n  int32 a = 0x10;\n}\n";
        let desc = parse_proto_file(input, Path::new("test.proto")).unwrap();
        assert_eq!(desc.messages[0].fields[0].number, 16);
    }

    #[test]
    fn leading_comments_before_syntax_are_allowed() {
        let input =
            "// Copyright\n/* block */\nsyntax = \"proto3\";\nmessage Foo { int32 a = 1; }\n";
        let desc = parse_proto_file(input, Path::new("test.proto")).unwrap();
        assert_eq!(desc.syntax, crate::types::Syntax::Proto3);
        assert_eq!(desc.messages[0].syntax, crate::types::Syntax::Proto3);
    }

    /// Parses `input`, which must fail because it uses an unsupported feature, returning the error's line, column, and
    /// message.
    fn unsupported_err(input: &str) -> (usize, usize, String) {
        match parse_proto_file(input, Path::new("test.proto")) {
            Err(Error::Unsupported {
                line,
                column,
                message,
                ..
            }) => (line, column, message),
            other => panic!("expected an unsupported feature error, got {other:?}"),
        }
    }

    #[test]
    fn editions_are_unsupported() {
        let expected = "editions are not supported (found `edition = \"2023\";`); use `syntax = \"proto2\";` or \
                        `syntax = \"proto3\";` instead";
        assert_eq!(
            unsupported_err("// comment\nedition = \"2023\";\nmessage A {}\n"),
            (2, 1, expected.to_string())
        );
        assert_eq!(
            unsupported_err("edition='20' \"23\";"),
            (1, 1, expected.to_string())
        );
        let (_, _, message) = unsupported_err("edition = 2023;");
        assert!(
            message.starts_with("editions are not supported; "),
            "{message}"
        );
        // `edition` is only a keyword at the start of a statement.
        assert!(
            parse_proto_file(
                "message edition { int32 edition = 1; }",
                Path::new("t.proto")
            )
            .is_ok()
        );
    }

    #[test]
    fn groups_are_unsupported() {
        let (line, column, message) = unsupported_err(
            "syntax = \"proto2\";\nmessage A {\n  optional group Result = 1 {\n    optional string url = 2;\n  }\n}\n",
        );
        assert_eq!((line, column), (3, 12));
        assert!(
            message.starts_with("group fields are not supported"),
            "{message}"
        );

        // In oneofs and extend blocks, too.
        let (line, column, _) = unsupported_err(
            "message A {\n  oneof o {\n    group G = 1 { optional int32 a = 2; }\n  }\n}\n",
        );
        assert_eq!((line, column), (3, 5));
        let (line, column, _) = unsupported_err(
            "message A { extensions 10 to 20; }\nextend A {\n  repeated group G = 10 {}\n}\n",
        );
        assert_eq!((line, column), (3, 12));

        // Types and fields named `group` (or starting with it) are not groups.
        let desc = parse_proto_file(
            "message A { optional groupThing group = 1; optional group.Thing other = 2; }",
            Path::new("t.proto"),
        )
        .unwrap();
        assert_eq!(desc.messages[0].fields.len(), 2);
    }

    #[test]
    fn unknown_escape_in_import() {
        assert_eq!(
            parse_err("import \"a\\q.proto\";\n"),
            (1, 8, "invalid escape sequence `\\q` in string".to_string())
        );
    }
}

#[cfg(test)]
mod lexical_tests {
    use std::path::Path;

    use super::parse_proto_file;
    use crate::types::{FieldType, FileDescriptor};

    fn parse(input: &str) -> FileDescriptor {
        parse_proto_file(input, Path::new("test.proto"))
            .unwrap_or_else(|e| panic!("failed to parse {input:?}: {e}"))
    }

    #[test]
    fn line_comments_may_contain_carriage_returns() {
        for input in [
            // A stray CR in the middle of a comment.
            "syntax = \"proto3\";\npackage cr;\n// mixed\rline endings\nmessage A {\n  int32 a = 1;\n}\n",
            // A comment ending in a CR, right before the next line's token. (As in protoc, a `}` after the CR would
            // be part of the comment.)
            "syntax = \"proto3\";\npackage cr;\nmessage A {\n  int32 a = 1; // trailing\r\n}\n",
            "syntax = \"proto3\";\npackage cr;\nmessage A {\n  int32 a = 1; // trailing\r} still a comment\n}\n",
            // A comment at the end of the file.
            "syntax = \"proto3\";\npackage cr;\nmessage A { int32 a = 1; }\n// end\r",
        ] {
            let desc = parse(input);
            assert_eq!(desc.package, "cr", "{input:?}");
            assert_eq!(desc.messages[0].fields[0].name, "a", "{input:?}");
        }

        // With classic Mac OS line endings, as in protoc, a line comment runs to the end of the file.
        let desc =
            parse("syntax = \"proto3\";\rpackage cr;\rmessage A {}\r// Comment.\rmessage B {}\r");
        assert_eq!(desc.package, "cr");
        assert_eq!(desc.messages.len(), 1);
    }

    #[test]
    fn form_feeds_and_vertical_tabs_are_whitespace() {
        for input in [
            "syntax\t=\t\"proto3\";\x0cpackage t3;\nmessage A{}",
            "syntax = \"proto3\";\x0bpackage t3;\x0b\x0cmessage\x0cA\x0b{\x0b}\x0c",
        ] {
            let desc = parse(input);
            assert_eq!(desc.package, "t3", "{input:?}");
            assert_eq!(desc.messages[0].name, "A", "{input:?}");
        }
    }

    #[test]
    fn leading_byte_order_mark_is_ignored() {
        let desc = parse("\u{feff}// About A.\nsyntax = \"proto3\";\npackage k4;\nmessage A {}\n");
        assert_eq!(desc.package, "k4");
        assert_eq!(desc.messages[0].name, "A");

        // Errors are located as if the BOM wasn't there.
        match parse_proto_file("\u{feff}syntax = \"proto3\";\n%", Path::new("test.proto")) {
            Err(crate::errors::Error::Parse { line, column, .. }) => {
                assert_eq!((line, column), (2, 1));
            }
            other => panic!("expected a parse error, got {other:?}"),
        }
    }

    #[test]
    fn labels_may_be_followed_directly_by_fully_qualified_types() {
        let desc = parse(
            "syntax = \"proto2\";\npackage ns;\nmessage A {\n  optional.ns.A a = 3;\n  repeated.ns.A b = 4;\n  \
             required/**/.ns.A c = 5;\n  optional optionalThing d = 6;\n}\nmessage optionalThing {}\n",
        );
        let fields = &desc.messages[0].fields;
        assert_eq!(fields.len(), 4);
        for field in &fields[..3] {
            assert!(
                matches!(&field.typ, FieldType::MessageOrEnum(name) if name == ".ns.A"),
                "{:?}",
                field.typ
            );
        }
        assert!(
            matches!(&fields[3].typ, FieldType::MessageOrEnum(name) if name == "optionalThing")
        );
    }
}
