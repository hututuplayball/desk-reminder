use std::io::Write;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const ADDR: &str = "127.0.0.1:47653";

pub fn listen(flag: Arc<AtomicBool>) {
    let Ok(listener) = TcpListener::bind(ADDR) else {
        return;
    };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            drop(stream);
            flag.store(true, Ordering::Relaxed);
        }
    });
}

pub fn notify_existing() {
    let Ok(addr) = ADDR.parse::<SocketAddr>() else {
        return;
    };
    for _ in 0..10 {
        if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(150)) {
            let _ = stream.write_all(b"show");
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
