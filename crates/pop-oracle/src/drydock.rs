//! A client for `drydock serve --stdio`: one JSON request per line, one
//! response per request.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

use crate::AnyResult;

pub struct Drydock {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

/// Why a `run` request returned.
#[derive(Debug, PartialEq)]
pub enum Stop {
    Breakpoint(u32),
    TimeReached,
    Other(String),
}

impl Drydock {
    pub fn start(binary: &Path) -> AnyResult<Self> {
        let mut child = Command::new(binary)
            .args(["serve", "--stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start Drydock at {}: {e}", binary.display()))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = BufReader::new(child.stdout.take().ok_or("no stdout")?);
        Ok(Self {
            child,
            stdin,
            stdout,
            next_id: 0,
        })
    }

    pub fn call(&mut self, method: &str, params: Value) -> AnyResult<Value> {
        self.next_id += 1;
        let request = json!({"id": self.next_id, "method": method, "params": params});
        writeln!(self.stdin, "{request}")?;
        self.stdin.flush()?;
        let mut line = String::new();
        if self.stdout.read_line(&mut line)? == 0 {
            return Err(format!("Drydock exited during {method}").into());
        }
        let mut response: Value = serde_json::from_str(&line)?;
        if let Some(error) = response.get("error") {
            return Err(format!("Drydock {method}: {error}").into());
        }
        Ok(response["result"].take())
    }

    /// Advances virtual time until a breakpoint or `seconds` have passed.
    pub fn run(&mut self, seconds: f64) -> AnyResult<Stop> {
        let result = self.call("run", json!({"seconds": seconds}))?;
        Ok(parse_stop(&result["stop"]))
    }

    /// Executes one instruction, to get off a breakpoint.
    pub fn step_instruction(&mut self) -> AnyResult<()> {
        self.call("run", json!({"max_insns": 1}))?;
        Ok(())
    }

    /// One scenario step, such as `{"key": "Return"}`.
    pub fn step(&mut self, step: Value) -> AnyResult<()> {
        let result = self.call("step", json!({"step": step}))?;
        if result["outcome"] != "ok" {
            return Err(format!("scenario step {step} failed: {}", result["outcome"]).into());
        }
        Ok(())
    }

    pub fn read(&mut self, addr: u32, len: usize) -> AnyResult<Vec<u8>> {
        /// The protocol's limit for one read.
        const CHUNK: usize = 1 << 20;
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            let n = (len - out.len()).min(CHUNK);
            let at = addr + out.len() as u32;
            let result = self.call("memory.read", json!({"addr": at, "len": n}))?;
            let hex = result["hex"].as_str().ok_or("memory.read without hex")?;
            out.extend(decode_hex(hex)?);
        }
        Ok(out)
    }

    pub fn write(&mut self, addr: u32, bytes: &[u8]) -> AnyResult<()> {
        self.call(
            "memory.write",
            json!({"addr": addr, "hex": encode_hex(bytes)}),
        )?;
        Ok(())
    }

    /// A general register of the current thread, by name (`"eax"`).
    pub fn register(&mut self, name: &str) -> AnyResult<u32> {
        let result = self.call("regs.get", json!({}))?;
        let value = result["regs"][name]
            .as_u64()
            .ok_or_else(|| format!("no register {name}"))?;
        Ok(value as u32)
    }

    pub fn read_u32(&mut self, addr: u32) -> AnyResult<u32> {
        let b = self.read(addr, 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

impl Drop for Drydock {
    fn drop(&mut self) {
        let _ = self.call("shutdown", json!({}));
        let _ = self.child.wait();
    }
}

fn parse_stop(stop: &Value) -> Stop {
    if let Some(addr) = stop["Breakpoint"]["addr"].as_u64() {
        Stop::Breakpoint(addr as u32)
    } else if stop == "TimeReached" {
        Stop::TimeReached
    } else {
        Stop::Other(stop.to_string())
    }
}

pub fn decode_hex(hex: &str) -> AnyResult<Vec<u8>> {
    if hex.len() % 2 != 0 {
        return Err("odd-length hex string".into());
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(Into::into))
        .collect()
}

pub fn encode_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}
