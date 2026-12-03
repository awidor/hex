//! A fake transcription service on loopback, for tests of what Hex sends and
//! how it reads the answer. No test reaches a real service.

use std::io::{Read as _, Write as _};
use std::net::TcpListener;

/// One request the fake service received.
pub(crate) struct Received {
    pub head: String,
    pub body: Vec<u8>,
}

impl Received {
    /// The value of the form field `name`, when the request has it.
    pub fn field(&self, name: &str) -> Option<String> {
        self.fields(name).into_iter().next()
    }

    pub fn fields(&self, name: &str) -> Vec<String> {
        let body = String::from_utf8_lossy(&self.body);
        let marker = format!("name=\"{name}\"\r\n\r\n");
        body.match_indices(&marker)
            .filter_map(|(at, _)| {
                let value = &body[at + marker.len()..];
                value.find("\r\n").map(|end| value[..end].to_string())
            })
            .collect()
    }

    /// The uploaded file's bytes. It is the body's last part.
    pub fn file(&self) -> Vec<u8> {
        let named = b"; filename=\"";
        let part = self
            .body
            .windows(named.len())
            .position(|window| window == named)
            .expect("the request uploads a file");
        let start = part
            + self.body[part..]
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
                .expect("the file part's headers end")
            + 4;
        let boundary = self
            .head
            .lines()
            .find_map(|line| line.split("boundary=").nth(1))
            .expect("a multipart boundary")
            .trim()
            .to_string();
        let closing = format!("\r\n--{boundary}--\r\n");
        let end = self.body.len() - closing.len();
        assert_eq!(&self.body[end..], closing.as_bytes());
        self.body[start..end].to_vec()
    }

    pub fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|line| {
            let (header, value) = line.split_once(':')?;
            header
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_string())
        })
    }
}

/// A fake service on loopback that answers each connection with the next
/// `(status, body)`, then returns what it received.
pub(crate) fn serve(
    answers: Vec<(u16, String)>,
) -> (String, std::thread::JoinHandle<Vec<Received>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut received = Vec::new();
        for (status, answer) in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = Vec::new();
            let mut buffer = [0u8; 16_384];
            let (head_end, length) = loop {
                let read = stream.read(&mut buffer).unwrap();
                assert!(read > 0, "the request ended before its head");
                bytes.extend_from_slice(&buffer[..read]);
                if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&bytes[..end]).to_string();
                    let length = head
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        // A GET carries no body and no length.
                        .unwrap_or(0);
                    break (end + 4, length);
                }
            };
            while bytes.len() < head_end + length {
                let read = stream.read(&mut buffer).unwrap();
                assert!(read > 0, "the request ended before its body");
                bytes.extend_from_slice(&buffer[..read]);
            }
            received.push(Received {
                head: String::from_utf8_lossy(&bytes[..head_end]).to_string(),
                body: bytes[head_end..head_end + length].to_vec(),
            });
            let reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
            stream.write_all(reply.as_bytes()).unwrap();
        }
        received
    });
    (base, server)
}

pub(crate) fn agent() -> ureq::Agent {
    crate::net::loopback_agent(|config| config.http_status_as_error(false))
}
