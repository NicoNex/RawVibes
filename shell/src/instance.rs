//! Windows opens each of several files chosen in Explorer with a process of its own: the first takes them all.

use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Result, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Whoever holds it on this computer is the first.
const PORT: u16 = 47_653;
const REPLY: &str = "rawvibes";
/// How long the files chosen together take to all arrive.
const TOGETHER: Duration = Duration::from_millis(500);

/// Files are handed only to the same user's.
fn user() -> String {
    std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default()
}

pub enum Role {
    /// To hear of other processes' files: [`listen`].
    First(TcpListener),
    /// The first one has the files now.
    HandedOver,
    Alone,
}

pub fn role(files: &[PathBuf]) -> Role {
    role_on(PORT, files)
}

fn role_on(port: u16, files: &[PathBuf]) -> Role {
    match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
        Ok(l) => Role::First(l),
        Err(_) if !files.is_empty() && send(port, files).is_ok() => Role::HandedOver,
        Err(_) => Role::Alone,
    }
}

fn send(port: u16, files: &[PathBuf]) -> Result<()> {
    // Its folder is not the other's.
    let files: Vec<PathBuf> = files.iter().map(std::path::absolute).collect::<Result<_>>()?;
    let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    c.set_read_timeout(Some(Duration::from_secs(3)))?;
    writeln!(c, "{}", serde_json::to_string(&(user(), files))?)?;
    let mut reply = String::new();
    BufReader::new(c.take(64)).read_line(&mut reply)?;
    if reply.trim() == REPLY { Ok(()) } else { Err(Error::from(ErrorKind::InvalidData)) }
}

fn receive(c: TcpStream) -> Result<Vec<PathBuf>> {
    c.set_nonblocking(false)?;
    c.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut line = String::new();
    BufReader::new((&c).take(1 << 20)).read_line(&mut line)?;
    let (from, files): (String, Vec<PathBuf>) = serde_json::from_str(&line)?;
    if from != user() {
        return Err(Error::from(ErrorKind::PermissionDenied));
    }
    writeln!(&c, "{REPLY}")?;
    Ok(files)
}

/// Hands `open` the files other processes were started with, those chosen together at once.
pub fn listen(l: TcpListener, open: impl Fn(Vec<PathBuf>) + Send + 'static) {
    std::thread::spawn(move || {
        while let Ok((first, _)) = l.accept() {
            let mut files = receive(first).unwrap_or_default();
            let mut until = Instant::now() + TOGETHER;
            let _ = l.set_nonblocking(true);
            while Instant::now() < until {
                match l.accept() {
                    Ok((c, _)) => {
                        files.extend(receive(c).unwrap_or_default());
                        until = Instant::now() + TOGETHER;
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(20)),
                }
            }
            let _ = l.set_nonblocking(false);
            if !files.is_empty() {
                files.sort();
                open(files);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_takes_all_files() {
        let Role::First(l) = role_on(0, &[]) else { panic!("no port") };
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        listen(l, move |f| tx.send(f).unwrap());
        for f in ["/b.RW2", "/a.RW2"] {
            assert!(matches!(role_on(port, &[f.into()]), Role::HandedOver));
        }
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), ["/a.RW2", "/b.RW2"].map(PathBuf::from));
        // Started with none: a window of its own.
        assert!(matches!(role_on(port, &[]), Role::Alone));
    }
}
