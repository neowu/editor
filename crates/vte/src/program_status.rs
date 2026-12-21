//! `OSC 7501`, the Program Status Protocol (revision 0.4).

use core::str;

use base64::Engine as _;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::GeneralPurpose;
use base64::engine::GeneralPurposeConfig;

const BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// A 4096 byte sequence less `OSC 7501 ;` and the shortest terminator.
const MAX_BODY: usize = 4088;
const MAX_KEY: usize = 16;
const MAX_ID: usize = 128;
const MAX_ID_LEVELS: usize = 8;
const MAX_SEGMENT: usize = 32;
const MAX_TITLE: (usize, usize) = (256, 192);
const MAX_MSG: (usize, usize) = (2732, 2048);

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum ProgramState {
    /// At rest, waiting for the user's next instruction.
    Idle,
    Working,
    /// Finished a piece of work the user has not seen yet.
    Done,
    /// Cannot continue until the user does something.
    Blocked,
    /// Failed and stopped.
    Error,
}

/// What a blocked program waits for.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum BlockedKind {
    Permission,
    Question,
    Auth,
}

/// The content of one record.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct ProgramStatus {
    pub state: ProgramState,
    pub kind: Option<BlockedKind>,
    /// A percentage; `None` is indeterminate.
    pub progress: Option<u8>,
    /// Stable identifier of the program, not a label.
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
}

/// One report: `status` replaces the record `id` (empty for the root record), and `None`
/// removes it with every record beneath it.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct ProgramStatusReport {
    pub id: String,
    pub status: Option<ProgramStatus>,
}

impl ProgramStatusReport {
    /// Parses the body after `7501;`. `None` means the whole report is ignored.
    pub(crate) fn parse(body: &[u8]) -> Option<Self> {
        if body.len() > MAX_BODY {
            return None;
        }

        let mut state = None;
        let mut id = None;
        let mut kind = None;
        let mut progress = None;
        let mut app = None;
        let mut title = None;
        let mut msg = None;

        for pair in body.split(|byte| *byte == b':') {
            let Some(separator) = pair.iter().position(|byte| *byte == b'=') else { continue };
            let key = pair[..separator].trim_ascii();
            let value = pair[separator + 1..].trim_ascii();
            if key.is_empty() || !key.iter().all(u8::is_ascii_lowercase) || !value.iter().copied().all(is_value_byte) {
                continue;
            }
            if key.len() > MAX_KEY {
                return None;
            }
            let value = str::from_utf8(value).ok()?;
            match key {
                b"state" => state = Some(value),
                b"id" => id = Some(value),
                b"kind" => kind = Some(value),
                b"progress" => progress = Some(value),
                b"app" => {
                    if value.len() > MAX_SEGMENT {
                        return None;
                    }
                    app = Some(value);
                }
                b"title" => title = Some(decode_text(value, MAX_TITLE)?),
                b"msg" => msg = Some(decode_text(value, MAX_MSG)?),
                _ => {}
            }
        }

        let id = match id {
            None => String::new(),
            Some(id) if is_id(id) => id.to_owned(),
            Some(_) => return None,
        };
        let state = match state? {
            "clear" => return Some(Self { id, status: None }),
            "idle" => ProgramState::Idle,
            "working" => ProgramState::Working,
            "done" => ProgramState::Done,
            "blocked" => ProgramState::Blocked,
            "error" => ProgramState::Error,
            _ => return None,
        };
        let kind = match kind {
            Some("permission") => Some(BlockedKind::Permission),
            Some("question") => Some(BlockedKind::Question),
            Some("auth") => Some(BlockedKind::Auth),
            _ => None,
        };
        let progress = progress
            .filter(|progress| progress.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|progress| progress.parse::<u8>().ok())
            .filter(|progress| *progress <= 100);

        Some(Self {
            id,
            status: Some(ProgramStatus {
                state,
                kind: kind.filter(|_| state == ProgramState::Blocked),
                progress: progress.filter(|_| matches!(state, ProgramState::Working | ProgramState::Blocked)),
                app: app.filter(|app| is_segment(app)).map(str::to_owned),
                title: title.filter(|title| !title.is_empty()),
                msg: msg.filter(|msg| !msg.is_empty()),
            }),
        })
    }
}

const fn is_value_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b',' | b'+' | b'/' | b'=' | b'-')
}

fn is_segment(segment: &str) -> bool {
    (1..=MAX_SEGMENT).contains(&segment.len())
        && segment.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'+' | b'-'))
}

fn is_id(id: &str) -> bool {
    id.len() <= MAX_ID && id.split('/').count() <= MAX_ID_LEVELS && id.split('/').all(is_segment)
}

/// Decodes a single line of base64 text; `None` discards the report.
fn decode_text(value: &str, (max_encoded, max_decoded): (usize, usize)) -> Option<String> {
    if value.len() > max_encoded {
        return None;
    }
    let text = String::from_utf8(BASE64.decode(value).ok()?).ok()?;
    (text.len() <= max_decoded && !text.chars().any(char::is_control)).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: ProgramState) -> ProgramStatus {
        ProgramStatus { state, kind: None, progress: None, app: None, title: None, msg: None }
    }

    fn parse(body: &str) -> Option<ProgramStatusReport> {
        ProgramStatusReport::parse(body.as_bytes())
    }

    fn parsed(body: &str) -> ProgramStatus {
        parse(body).unwrap().status.unwrap()
    }

    #[test]
    fn parse_reads_every_key() {
        assert_eq!(
            parse(
                "state=blocked:kind=permission:app=terraform:id=eu-west/apply:progress=40:title=RVUgV2VzdA==:msg=QXBwbHk/"
            ),
            Some(ProgramStatusReport {
                id: "eu-west/apply".to_owned(),
                status: Some(ProgramStatus {
                    state: ProgramState::Blocked,
                    kind: Some(BlockedKind::Permission),
                    progress: Some(40),
                    app: Some("terraform".to_owned()),
                    title: Some("EU West".to_owned()),
                    msg: Some("Apply?".to_owned()),
                }),
            })
        );
        assert_eq!(parsed("state=idle"), status(ProgramState::Idle));
        assert_eq!(parsed("state=working"), status(ProgramState::Working));
        assert_eq!(parsed("state=done"), status(ProgramState::Done));
        assert_eq!(parsed("state=error"), status(ProgramState::Error));
        assert_eq!(parsed("state=blocked:kind=question").kind, Some(BlockedKind::Question));
        assert_eq!(parsed("state=blocked:kind=auth").kind, Some(BlockedKind::Auth));
    }

    #[test]
    fn parse_requires_a_known_state() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("app=brew"), None);
        assert_eq!(parse("state=paused"), None);
        assert_eq!(parse("state="), None);
        assert_eq!(parse("state=done:state=paused"), None);
    }

    #[test]
    fn parse_clear_addresses_a_record_or_all() {
        assert_eq!(parse("state=clear"), Some(ProgramStatusReport { id: String::new(), status: None }));
        assert_eq!(
            parse("state=clear:id=us-east"),
            Some(ProgramStatusReport { id: "us-east".to_owned(), status: None })
        );
    }

    #[test]
    fn parse_skips_malformed_pairs_and_unknown_keys() {
        assert_eq!(parsed("nonsense:=x:State=idle:state=done:future=1:app=a b"), status(ProgramState::Done));
        assert_eq!(parsed(" state = working : progress = 7 ").progress, Some(7));
        assert_eq!(parsed("state=done:app=a;b:app=brew:kind=x;y").app, Some("brew".to_owned()));
        assert_eq!(parse("state=done;x=1:app=brew"), None);
    }

    #[test]
    fn parse_takes_the_last_value_of_a_repeated_key() {
        assert_eq!(parsed("state=working:state=done"), status(ProgramState::Done));
        assert_eq!(parsed("state=done:app=a:app=b").app, Some("b".to_owned()));
    }

    #[test]
    fn parse_drops_values_that_do_not_fit_the_state() {
        assert_eq!(parsed("state=done:kind=auth:progress=50"), status(ProgramState::Done));
        assert_eq!(parsed("state=working:kind=auth:progress=50").kind, None);
        assert_eq!(parsed("state=blocked:kind=later").kind, None);
        assert_eq!(parsed("state=working:progress=100").progress, Some(100));
        assert_eq!(parsed("state=working:progress=101").progress, None);
        assert_eq!(parsed("state=working:progress=+5").progress, None);
        assert_eq!(parsed("state=working:progress=").progress, None);
        assert_eq!(parsed("state=done:app=a/b").app, None);
        assert_eq!(parsed("state=done:app=").app, None);
        assert_eq!(parsed("state=done:msg=").msg, None);
    }

    #[test]
    fn parse_ignores_a_report_with_an_invalid_id() {
        assert_eq!(parse("state=done:id="), None);
        assert_eq!(parse("state=done:id=a//b"), None);
        assert_eq!(parse("state=done:id=a,b"), None);
        assert_eq!(parse(&format!("state=done:id={}", "a".repeat(33))), None);
        assert_eq!(parse("state=done:id=1/2/3/4/5/6/7/8/9"), None);
        assert_eq!(parse("state=done:id=1/2/3/4/5/6/7/8").unwrap().id, "1/2/3/4/5/6/7/8");
        let long = vec!["a".repeat(32); 4].join("/");
        assert_eq!(long.len(), 131);
        assert_eq!(parse(&format!("state=done:id={long}")), None);
    }

    #[test]
    fn parse_discards_a_report_that_breaks_a_limit() {
        assert_eq!(parse(&format!("state=done:{}=1", "k".repeat(17))), None);
        assert_eq!(parsed(&format!("state=done:{}=1", "k".repeat(16))), status(ProgramState::Done));
        assert_eq!(parse(&format!("state=done:app={}", "a".repeat(33))), None);
        assert_eq!(parse(&format!("state=done:app={}:app=ok", "a".repeat(33))), None);
        // 193 decoded bytes, 258 encoded.
        assert_eq!(parse(&format!("state=done:title={}", BASE64.encode("a".repeat(193)))), None);
        assert_eq!(
            parsed(&format!("state=done:title={}", BASE64.encode("a".repeat(192)))).title,
            Some("a".repeat(192))
        );
        assert_eq!(parse(&format!("state=done:msg={}", BASE64.encode("a".repeat(2049)))), None);
        assert_eq!(parsed(&format!("state=done:msg={}", BASE64.encode("a".repeat(2048)))).msg, Some("a".repeat(2048)));
        assert_eq!(parse(&format!("state=done:future={}", "a".repeat(MAX_BODY))), None);
    }

    #[test]
    fn parse_discards_text_that_is_not_one_clean_line() {
        assert_eq!(parsed("state=done:msg=aGk").msg, Some("hi".to_owned()));
        assert_eq!(parsed("state=done:msg=aGk=").msg, Some("hi".to_owned()));
        assert_eq!(parsed(&format!("state=done:msg={}", BASE64.encode("完成"))).msg, Some("完成".to_owned()));
        assert_eq!(parse("state=done:msg=a"), None);
        assert_eq!(parse(&format!("state=done:msg={}", BASE64.encode("a\nb"))), None);
        assert_eq!(parse(&format!("state=done:title={}", BASE64.encode("a\u{9b}b"))), None);
        assert_eq!(parse(&format!("state=done:msg={}", BASE64.encode([0xff, 0xfe]))), None);
        assert_eq!(parse(&format!("state=done:msg={}:msg=aGk=", BASE64.encode("a\tb"))), None);
    }
}
