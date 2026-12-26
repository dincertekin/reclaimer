//! macOS and Linux: receiving an open file from a program that has more
//! rights than we do. The file travels over a Unix socket.

use std::fs::File;
use std::io;
use std::mem;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::{Command, Stdio};

/// Runs `command`, which should send one open file to its standard output.
/// `None` if it didn't, for example because the user cancelled.
pub fn file_from(command: &mut Command) -> io::Result<Option<File>> {
    let (ours, theirs) = pair()?;
    let mut child = command.stdout(Stdio::from(theirs)).spawn()?;
    // `command` keeps its copy of the socket until it gets another output.
    // While that's open, a program that sends nothing would leave us waiting.
    command.stdout(Stdio::null());

    let received = receive(&ours);
    let status = child.wait()?;
    Ok(received?.filter(|_| status.success()).map(File::from))
}

fn pair() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    // SAFETY: socketpair fills `fds` with two new descriptors on success.
    if unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, fds.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both descriptors are new, and nothing else owns them.
    let (ours, theirs) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    // The program must not inherit our end: it would never see us hang up.
    // SAFETY: fcntl only changes a flag of a descriptor we own.
    if unsafe { libc::fcntl(ours.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((ours, theirs))
}

/// Receives one file descriptor sent with SCM_RIGHTS. `None` if the sender
/// closed the socket without sending one.
fn receive(socket: &OwnedFd) -> io::Result<Option<OwnedFd>> {
    let mut data = [0_u8; 64];
    let mut iov = libc::iovec {
        iov_base: data.as_mut_ptr().cast(),
        iov_len: data.len(),
    };
    // u64 storage keeps the control buffer aligned for cmsghdr.
    let mut control = [0_u64; 8];

    // SAFETY: msghdr is plain data; every pointer we set outlives recvmsg,
    // and the CMSG macros only walk within `control`.
    unsafe {
        let mut msg: libc::msghdr = mem::zeroed();
        msg.msg_iov = &raw mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = mem::size_of_val(&control) as _;

        if libc::recvmsg(socket.as_raw_fd(), &raw mut msg, 0) < 0 {
            return Err(io::Error::last_os_error());
        }
        let cmsg = libc::CMSG_FIRSTHDR(&raw const msg);
        if cmsg.is_null()
            || (*cmsg).cmsg_level != libc::SOL_SOCKET
            || (*cmsg).cmsg_type != libc::SCM_RIGHTS
        {
            return Ok(None);
        }
        let fd = std::ptr::read_unaligned(libc::CMSG_DATA(cmsg) as *const libc::c_int);
        Ok(Some(OwnedFd::from_raw_fd(fd)))
    }
}

/// Sends an open file to whoever holds the other end of `socket`.
#[cfg(any(target_os = "linux", test))]
pub fn send(socket: &impl AsRawFd, file: &File) -> io::Result<()> {
    const FD_LEN: libc::c_uint = mem::size_of::<libc::c_int>() as libc::c_uint;
    let mut data = [0_u8; 1]; // a message can't be empty
    let mut iov = libc::iovec {
        iov_base: data.as_mut_ptr().cast(),
        iov_len: data.len(),
    };
    let mut control = [0_u64; 8];

    // SAFETY: msghdr is plain data; every pointer we set outlives sendmsg,
    // and one descriptor's control message fits in `control`.
    let sent = unsafe {
        let mut msg: libc::msghdr = mem::zeroed();
        msg.msg_iov = &raw mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = libc::CMSG_SPACE(FD_LEN) as _;
        let cmsg = libc::CMSG_FIRSTHDR(&raw const msg);
        (*cmsg).cmsg_level = libc::SOL_SOCKET;
        (*cmsg).cmsg_type = libc::SCM_RIGHTS;
        (*cmsg).cmsg_len = libc::CMSG_LEN(FD_LEN) as _;
        std::ptr::write_unaligned(libc::CMSG_DATA(cmsg) as *mut libc::c_int, file.as_raw_fd());
        libc::sendmsg(socket.as_raw_fd(), &raw const msg, 0)
    };
    if sent < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn an_open_file_arrives_usable() {
        let (ours, theirs) = pair().unwrap();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        send(&theirs, &File::open(path).unwrap()).unwrap();

        let mut text = String::new();
        let mut file = File::from(receive(&ours).unwrap().unwrap());
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, std::fs::read_to_string(path).unwrap());
    }

    #[test]
    fn a_program_that_sends_no_file_gives_none() {
        assert!(file_from(&mut Command::new("true")).unwrap().is_none());
        assert!(file_from(&mut Command::new("false")).unwrap().is_none());
    }
}
