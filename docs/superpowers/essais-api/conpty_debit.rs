//! Sonde du 4e (à copier dans crates/infrastructure/tests pour la lancer :
//! `GROS=<fichier> cargo test --release -p infrastructure --test conpty_debit
//! -- --ignored --nocapture --test-threads=1`) : débit de la ConPTY seule
//! (lecture brute) et de la session (analyse alacritty), sans fenêtre.
use std::io::Read;
use std::sync::Arc;
use std::time::{Duration, Instant};

use application::fakes::CountingNotify;
use application::ports::SessionFactory;
use domain::grid::GridSize;
use domain::profile::Profile;
use infrastructure::local_session::LocalSessionFactory;
use portable_pty::{native_pty_system, CommandBuilder, PtySize};

fn file() -> String {
    std::env::var("GROS").expect("GROS")
}

#[test]
#[ignore]
fn brut() {
    let pair = native_pty_system()
        .openpty(PtySize { rows: 40, cols: 120, pixel_width: 0, pixel_height: 0 })
        .unwrap();
    let mut cmd = CommandBuilder::new("cmd.exe");
    cmd.args(["/c", "type", &file()]);
    let mut reader = pair.master.try_clone_reader().unwrap();
    let mut writer = pair.master.take_writer().unwrap();
    let t0 = Instant::now();
    let mut child = pair.slave.spawn_command(cmd).unwrap();
    drop(pair.slave);
    let master = pair.master;
    let h = std::thread::spawn(move || {
        let mut buf = vec![0u8; 16 * 1024];
        let mut n_total = 0u64;
        let mut answered = false;
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if !answered && buf[..n].windows(4).any(|w| w == b"\x1b[6n") {
                        use std::io::Write;
                        let _ = writer.write_all(b"\x1b[1;1R");
                        answered = true;
                    }
                    n_total += n as u64;
                }
            }
        }
        n_total
    });
    let _ = child.wait();
    let t_exit = t0.elapsed();
    drop(master);
    let n = h.join().unwrap();
    eprintln!("BRUT : sortie à {t_exit:?}, {n} octets, total {:?}", t0.elapsed());
}

#[test]
#[ignore]
fn session() {
    let notify = Arc::new(CountingNotify::default());
    let mut p = Profile::new("cmd", "cmd.exe");
    p.args = vec!["/c".into(), "type".into(), file()];
    let t0 = Instant::now();
    let s = LocalSessionFactory::new(10_000)
        .open(&p, GridSize { cols: 120, rows: 40 }, notify)
        .unwrap();
    while s.exit_status().is_none() {
        std::thread::sleep(Duration::from_millis(10));
    }
    eprintln!("SESSION : sortie à {:?}, {} octets", t0.elapsed(), s.bytes_received());
}
