#![cfg(test)]

//! Use the same HTTP endpoint and token the worker gave the running CLI before the update.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

use protocol::fixtures::mcp::request;
use serde_json::{Value, json};

use crate::support::{TIMEOUT, TestDaemon};
use crate::tools::last_told;

struct Agent {
    url: String,
    authorization: String,
}

pub(crate) struct Subscription {
    agent: Agent,
    stream: BufReader<TcpStream>,
}

impl Subscription {
    pub(crate) fn before_update(daemon: &TestDaemon) -> Self {
        let (url, authorization) = last_told(daemon);
        let agent = Agent { url, authorization };
        agent.check_discovery("older");
        assert!(!agent.lists_project());
        let mut stream = agent.post("subscriptions/listen", &json!({"notifications":{"toolsListChanged":true}}));
        assert_eq!(event(&mut stream)["method"], "notifications/subscriptions/acknowledged");
        Self { agent, stream }
    }

    pub(crate) fn check_update(mut self) {
        let change = event(&mut self.stream);
        assert_eq!(change["method"], "notifications/tools/list_changed");
        assert_eq!(change["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"], 7);
        assert!(self.agent.lists_project());
        let result = self.agent.result("tools/call", &json!({"name":"get_project","arguments":{}}));
        assert_eq!(result["isError"], false, "{result}");
        assert!(result["structuredContent"]["name"].is_string());
        self.agent.check_discovery(protocol::Build::UNSTAMPED.version());
    }
}

impl Agent {
    fn check_discovery(&self, version: &str) {
        let server = self.result("server/discover", &json!({}));
        assert_eq!(server["capabilities"]["tools"]["listChanged"], true);
        assert_eq!(server["_meta"]["io.modelcontextprotocol/serverInfo"]["version"], version);
    }

    fn lists_project(&self) -> bool {
        let listed = self.result("tools/list", &json!({}));
        listed["tools"].as_array().unwrap().iter().any(|tool| tool["name"] == "get_project")
    }

    fn result(&self, method: &str, params: &Value) -> Value {
        let mut response = self.post(method, params);
        let mut body = String::new();
        response.read_to_string(&mut body).unwrap();
        let mut message: Value = serde_json::from_str(&body).unwrap();
        assert!(message.get("result").is_some(), "{method} failed: {message}");
        message["result"].take()
    }

    fn post(&self, method: &str, params: &Value) -> BufReader<TcpStream> {
        let (host, path) = self.url.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let mut stream = TcpStream::connect_timeout(&host.parse().unwrap(), TIMEOUT).unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        stream.set_write_timeout(Some(TIMEOUT)).unwrap();
        let body = request(method, params);
        let name = if method == "tools/call" { "Mcp-Name: get_project\r\n" } else { "" };
        // HTTP/1.0 leaves the event stream unchunked so the test can read SSE lines directly.
        write!(
            stream,
            "POST /{path} HTTP/1.0\r\nHost: {host}\r\nAuthorization: {}\r\n\
            Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
            Mcp-Method: {method}\r\n{name}Mcp-Protocol-Version: {}\r\n\
            Content-Length: {}\r\nConnection: close\r\n\r\n",
            self.authorization,
            protocol::mcp::VERSION,
            body.len()
        )
        .unwrap();
        stream.write_all(&body).unwrap();
        let mut response = BufReader::new(stream);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert_ne!(response.read_line(&mut headers).unwrap(), 0, "{method}");
        }
        assert_eq!(headers.split_whitespace().nth(1), Some("200"), "{method}: {headers}");
        response
    }
}

fn event(response: &mut BufReader<TcpStream>) -> Value {
    let mut line = String::new();
    loop {
        line.clear();
        assert_ne!(response.read_line(&mut line).unwrap(), 0, "the subscription ended");
        if let Some(data) = line.strip_prefix("data: ") {
            return serde_json::from_str(data).unwrap();
        }
    }
}
