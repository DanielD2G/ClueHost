//! Protocolo del canal de control local de ClueHost: un objeto JSON por linea.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

pub const PROTOCOL_VERSION: u32 = 1;
pub const PIPE_NAME: &str = r"\\.\pipe\ClueHost.Control";
/// Longest line either side accepts: 4 MiB, so a 2 MiB cover fits in base64 with room to spare.
pub const MAX_LINE_BYTES: usize = 4 << 20;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Request {
    pub id: u64,
    pub cmd: String,
    pub args: Value,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Response { id: Option<u64>, result: Result<Value, ErrorBody> },
    Event { name: String, data: Value },
}

#[derive(Debug)]
pub enum DecodeError {
    Json(serde_json::Error),
    /// Valid JSON that is neither a response nor an event.
    UnknownShape,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Json(e) => write!(f, "invalid JSON: {e}"),
            DecodeError::UnknownShape => write!(f, "message is neither a response nor an event"),
        }
    }
}

impl std::error::Error for DecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DecodeError::Json(e) => Some(e),
            DecodeError::UnknownShape => None,
        }
    }
}

impl From<serde_json::Error> for DecodeError {
    fn from(e: serde_json::Error) -> Self {
        DecodeError::Json(e)
    }
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Hello {
    pub protocol: u32,
    pub version: String,
    pub host_name: String,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Status {
    pub streaming: bool,
    pub pairing_pending: bool,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Client {
    pub uuid: String,
    pub name: String,
    pub connected: bool,
}

/// Serializes a request as one JSON line terminated by '\n'.
pub fn encode_request(req: &Request) -> String {
    let mut s = serde_json::to_string(req).expect("Request is always serializable");
    s.push('\n');
    s
}

/// Parses one line (with or without trailing newline) from the host.
pub fn decode_line(line: &str) -> Result<Incoming, DecodeError> {
    let v: Value = serde_json::from_str(line.trim_end_matches(['\r', '\n']))?;
    let obj = v.as_object().ok_or(DecodeError::UnknownShape)?;

    if let Some(name) = obj.get("event").and_then(Value::as_str) {
        return Ok(Incoming::Event {
            name: name.to_owned(),
            data: obj.get("data").cloned().unwrap_or(Value::Null),
        });
    }

    let ok = obj.get("ok").and_then(Value::as_bool).ok_or(DecodeError::UnknownShape)?;
    let id = match obj.get("id") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_u64().ok_or(DecodeError::UnknownShape)?),
    };
    let result = if ok {
        Ok(obj.get("result").cloned().unwrap_or(Value::Null))
    } else {
        let err = obj.get("error").cloned().ok_or(DecodeError::UnknownShape)?;
        Err(serde_json::from_value::<ErrorBody>(err)?)
    };
    Ok(Incoming::Response { id, result })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn max_line_fits_a_2mib_cover_in_base64() {
        assert_eq!(MAX_LINE_BYTES, 4 * 1024 * 1024);
        let cover_b64 = (2 * 1024 * 1024usize).div_ceil(3) * 4;
        assert!(cover_b64 + 1024 < MAX_LINE_BYTES);
    }

    #[test]
    fn encodes_request_as_single_line() {
        let req = Request { id: 7, cmd: "hello".into(), args: json!({"a": 1}) };
        let s = encode_request(&req);
        assert!(s.ends_with('\n'));
        assert_eq!(s.matches('\n').count(), 1);
        let v: serde_json::Value = serde_json::from_str(s.trim_end()).unwrap();
        assert_eq!(v["id"], 7);
        assert_eq!(v["cmd"], "hello");
        assert_eq!(v["args"], json!({"a": 1}));
    }

    #[test]
    fn decodes_ok_response() {
        let r = decode_line(r#"{"id":1,"ok":true,"result":{"a":1}}"#).unwrap();
        assert_eq!(r, Incoming::Response { id: Some(1), result: Ok(json!({"a": 1})) });
    }

    #[test]
    fn decodes_error_response() {
        let r = decode_line(r#"{"id":2,"ok":false,"error":{"code":"not_found","message":"x"}}"#).unwrap();
        assert_eq!(
            r,
            Incoming::Response {
                id: Some(2),
                result: Err(ErrorBody { code: "not_found".into(), message: "x".into() })
            }
        );
    }

    #[test]
    fn decodes_null_id_error() {
        let r = decode_line(r#"{"id":null,"ok":false,"error":{"code":"bad_json","message":"m"}}"#).unwrap();
        match r {
            Incoming::Response { id: None, result: Err(e) } => assert_eq!(e.code, "bad_json"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn decodes_event() {
        let r = decode_line(r#"{"event":"pairing.pin_required","data":{}}"#).unwrap();
        assert_eq!(r, Incoming::Event { name: "pairing.pin_required".into(), data: json!({}) });
    }

    #[test]
    fn pipe_name_has_two_leading_backslashes() {
        assert_eq!(PIPE_NAME, "\\\\.\\pipe\\ClueHost.Control");
    }

    #[test]
    fn rejects_malformed_id() {
        for l in [
            r#"{"id":-1,"ok":true,"result":1}"#,
            r#"{"id":1.5,"ok":true,"result":1}"#,
            r#"{"id":"1","ok":true,"result":1}"#,
        ] {
            assert!(matches!(decode_line(l), Err(DecodeError::UnknownShape)), "{l}");
        }
    }

    #[test]
    fn absent_id_is_none() {
        let r = decode_line(r#"{"ok":true,"result":1}"#).unwrap();
        assert_eq!(r, Incoming::Response { id: None, result: Ok(json!(1)) });
    }

    #[test]
    fn ok_without_result_is_null() {
        let r = decode_line(r#"{"id":3,"ok":true}"#).unwrap();
        assert_eq!(r, Incoming::Response { id: Some(3), result: Ok(Value::Null) });
    }

    #[test]
    fn event_without_data_is_null() {
        let r = decode_line(r#"{"event":"x"}"#).unwrap();
        assert_eq!(r, Incoming::Event { name: "x".into(), data: Value::Null });
    }

    #[test]
    fn error_response_without_error_is_rejected() {
        assert!(matches!(decode_line(r#"{"id":1,"ok":false}"#), Err(DecodeError::UnknownShape)));
    }

    #[test]
    fn error_body_with_bad_fields_is_rejected() {
        for l in [
            r#"{"id":1,"ok":false,"error":{"code":"a"}}"#,
            r#"{"id":1,"ok":false,"error":{"message":"m"}}"#,
            r#"{"id":1,"ok":false,"error":{"code":1,"message":"m"}}"#,
            r#"{"id":1,"ok":false,"error":"str"}"#,
        ] {
            assert!(decode_line(l).is_err(), "{l}");
        }
    }

    #[test]
    fn event_wins_over_response_fields() {
        let r = decode_line(r#"{"id":1,"ok":true,"event":"e","data":2}"#).unwrap();
        assert_eq!(r, Incoming::Event { name: "e".into(), data: json!(2) });
    }

    #[test]
    fn rejects_non_object_lines() {
        for l in ["[]", "1", r#""x""#, "null"] {
            assert!(matches!(decode_line(l), Err(DecodeError::UnknownShape)), "{l}");
        }
    }

    #[test]
    fn accepts_crlf_termination() {
        let r = decode_line("{\"event\":\"e\",\"data\":{}}\r\n").unwrap();
        assert_eq!(r, Incoming::Event { name: "e".into(), data: json!({}) });
    }

    #[test]
    fn rejects_non_bool_ok() {
        for l in [r#"{"id":1,"ok":"true","result":1}"#, r#"{"id":1,"ok":1,"result":1}"#] {
            assert!(matches!(decode_line(l), Err(DecodeError::UnknownShape)), "{l}");
        }
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode_line("nope").is_err());
        assert!(decode_line(r#"{"foo":1}"#).is_err());
    }
}
