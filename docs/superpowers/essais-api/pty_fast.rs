use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use portable_pty::{native_pty_system, CommandBuilder, PtySize};

/// Fast-exit command; real-adapter sequence. mode: "master_only" keeps writer alive.
pub fn run(drop_writer: bool) -> anyhow::Result<()> {
    let pair = native_pty_system().openpty(PtySize::default())?;
    let mut cmd = CommandBuilder::new("cmd.exe");
    cmd.args(["/c", "echo fast exit text & exit 7"]);
    let t0 = Instant::now();
    let mut child = pair.slave.spawn_command(cmd)?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader()?;
    let mut writer = pair.master.take_writer()?;
    let (tx, rx) = mpsc::channel::<String>();
    let txr = tx.clone();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    all.extend_from_slice(&buf[..n]);
                    // answer ConPTY's cursor query like Term would
                    if buf[..n].windows(4).any(|w| w == b"\x1b[6n") {
                        let _ = txr.send("CPR".into());
                    }
                }
                Err(e) => { let _ = txr.send(format!("ERR {e}")); break; }
            }
        }
        let _ = txr.send(format!("EOF text={:?}", String::from_utf8_lossy(&all).contains("fast exit text")));
    });
    let txw = tx.clone();
    std::thread::spawn(move || {
        let s = child.wait();
        let _ = txw.send(format!("WAIT {:?}", s.map(|s| s.exit_code())));
    });
    let mut master = Some(pair.master);
    let mut writer_slot = Some(());
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let Ok(msg) = rx.recv_timeout(Duration::from_millis(200)) else { continue };
        println!("  [{:?}] {msg}", t0.elapsed());
        if msg == "CPR" { writer.write_all(b"\x1b[1;1R")?; writer.flush()?; }
        if msg.starts_with("WAIT") {
            master = None; // drop master (ClosePseudoConsole on Windows)
            if drop_writer { writer = Box::new(std::io::sink()); writer_slot = None; }
            println!("  dropped master (writer dropped: {drop_writer})");
        }
        if msg.starts_with("EOF") || msg.starts_with("ERR") { break; }
    }
    let _ = (master, writer_slot);
    Ok(())
}
