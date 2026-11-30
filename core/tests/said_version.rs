//! The version the app gives servers is the one it was built as, not a number copied by hand.

#[path = "common/repository.rs"]
mod repository;

use std::io::{BufRead, BufReader, Write};

/// What a server is told in the User-Agent by the first request of a connection.
fn user_agent_sent() -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        c.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
        let lines: Vec<String> = BufReader::new(&c).lines().map(|l| l.unwrap()).take_while(|l| !l.is_empty()).collect();
        c.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").unwrap();
        lines.iter().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case("user-agent")).map(|(_, v)| v.to_string()))
    });
    // The listener is gone by the second request, so connecting fails; only what the first one said matters.
    let _ = gs_core::immich::Server::connect(&url, false);
    server.join().unwrap().expect("a User-Agent is sent")
}

#[test]
fn servers_are_told_the_version_this_was_built_as() {
    assert_eq!(user_agent_sent(), format!("GallerySyncher/{}", repository::version()));
}
