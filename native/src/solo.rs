//! 창을 하나로 모은다. 탐색기에서 문서를 또 열면 새 창 대신 이미 떠 있는 창의 탭으로 보낸다.

use std::io::{Read, Write};
use std::sync::mpsc::{channel, Receiver, Sender};

/// 떠 있는 창에 넘겼으면 None. 처음 뜨는 것이면 뒤에 오는 문서들을 보내고 받을 곳
pub fn claim(paths: &[String]) -> Option<(Sender<Vec<String>>, Receiver<Vec<String>>)> {
    let (to, from) = channel();
    // 여럿을 골라 열면 문서마다 프로그램이 한꺼번에 켜진다. 먼저 자리를 잡지 못한 쪽은 다시 보내 본다.
    for _ in 0..20 {
        if send(paths) { return None }
        if listen(to.clone()) { return Some((to, from)) }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // 앞의 창이 답하지 않으면 따로 뜬다.
    Some((to, from))
}

fn write(mut to: impl Write, paths: &[String]) -> bool { serde_json::to_vec(paths).is_ok_and(|b| to.write_all(&b).is_ok()) }
fn read(from: impl Read, to: &Sender<Vec<String>>) {
    let mut b = vec![];
    // 다른 프로그램이 엉뚱한 것을 보내도 1MB까지만 읽는다.
    if from.take(1 << 20).read_to_end(&mut b).is_ok() { if let Ok(p) = serde_json::from_slice(&b) { let _ = to.send(p); } }
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::os::windows::io::FromRawHandle;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, HANDLE};
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
    use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT};
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

    /// 이 컴퓨터의 다른 사용자와 섞이지 않게 이름에 사용자를 넣는다. 기본 보안 설정이 다른 사용자의 쓰기를 막는다.
    fn name() -> String { format!(r"\\.\pipe\betterms-native-{}", std::env::var("USERNAME").unwrap_or_default()) }

    pub fn send(paths: &[String]) -> bool {
        let Ok(f) = std::fs::OpenOptions::new().write(true).open(name()) else { return false };
        // 방금 누른 쪽은 이 프로그램이라, 앞의 창이 앞으로 나올 수 있게 허락한다.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        write(f, paths)
    }

    pub fn listen(to: Sender<Vec<String>>) -> bool {
        let make = |first| unsafe { CreateNamedPipeW(&HSTRING::from(name()), PIPE_ACCESS_INBOUND | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { Default::default() }, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 0, 65536, 0, None) };
        let first = make(true);
        if first.is_invalid() { return false }
        let mut next = first.0 as isize;
        std::thread::spawn(move || loop {
            let pipe = HANDLE(next as _);
            let on = unsafe { ConnectNamedPipe(pipe, None) }.is_ok_and(|_| true) || std::io::Error::last_os_error().raw_os_error() == Some(ERROR_PIPE_CONNECTED.0 as i32);
            // 다음 것을 먼저 만들어 두어야 그 사이에 온 문서를 놓치지 않는다.
            let more = make(false);
            let f = unsafe { std::fs::File::from_raw_handle(pipe.0) };
            if on { read(f, &to) }
            if more.is_invalid() { return }
            next = more.0 as isize;
        });
        true
    }
}

#[cfg(unix)]
mod os {
    use super::*;
    use std::os::unix::net::{UnixListener, UnixStream};

    /// 개발용
    fn at() -> Option<std::path::PathBuf> { Some(crate::recent::file()?.with_file_name("native.sock")) }
    pub fn send(paths: &[String]) -> bool { at().and_then(|p| UnixStream::connect(p).ok()).is_some_and(|s| write(s, paths)) }
    pub fn listen(to: Sender<Vec<String>>) -> bool {
        let Some(p) = at() else { return false };
        let _ = p.parent().map(std::fs::create_dir_all);
        let _ = std::fs::remove_file(&p);
        let Ok(l) = UnixListener::bind(p) else { return false };
        std::thread::spawn(move || for s in l.incoming().flatten() { read(s, &to) });
        true
    }
}

use os::{listen, send};
