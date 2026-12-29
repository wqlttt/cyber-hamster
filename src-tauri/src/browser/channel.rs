//! The browser starts a short-lived copy of the executable for stdio. Forward
//! exactly one framed request to the instance that holds the library lock.
//! No TCP listener and no additional writer to the SQLite database.
use std::{io, path::Path};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

#[cfg(unix)]
mod platform {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
        path::PathBuf,
    };
    use tokio::net::{UnixListener, UnixStream};

    pub struct Listener(UnixListener, PathBuf, u64);

    impl Listener {
        pub fn bind(dir: &Path) -> io::Result<Self> {
            let path = dir.join("reading.sock");
            // Only the desktop instance holding the library lock can bind.
            if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_socket()) {
                fs::remove_file(&path)?;
            }
            let listener = UnixListener::bind(&path)?;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
            let ino = fs::symlink_metadata(&path)?.ino();
            Ok(Self(listener, path, ino))
        }

        pub async fn accept(&mut self) -> io::Result<UnixStream> {
            self.0.accept().await.map(|(socket, _)| socket)
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            // A rapid reconnect may have installed a new listener already.
            if fs::symlink_metadata(&self.1).is_ok_and(|m| m.ino() == self.2) {
                let _ = fs::remove_file(&self.1);
            }
        }
    }

    pub async fn connect(dir: &Path) -> io::Result<UnixStream> {
        UnixStream::connect(dir.join("reading.sock")).await
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
    };

    pub struct Listener(NamedPipeServer, String);

    impl Listener {
        pub fn bind(dir: &Path) -> io::Result<Self> {
            let name = format!(r"\\.\pipe\cyberhamster-{}", uuid::Uuid::new_v4());
            let server = ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .create(&name)?;
            std::fs::write(dir.join("reading.pipe"), &name)?;
            Ok(Self(server, name))
        }

        pub async fn accept(&mut self) -> io::Result<NamedPipeServer> {
            self.0.connect().await?;
            let next = ServerOptions::new()
                .reject_remote_clients(true)
                .create(&self.1)?;
            Ok(std::mem::replace(&mut self.0, next))
        }
    }

    pub async fn connect(dir: &Path) -> io::Result<NamedPipeClient> {
        let name = std::fs::read_to_string(dir.join("reading.pipe"))?;
        if !name.starts_with(r"\\.\pipe\cyberhamster-") {
            return Err(io::ErrorKind::InvalidData.into());
        }
        ClientOptions::new().open(name)
    }
}

pub use platform::{Listener, connect};

pub fn length(header: [u8; 4]) -> io::Result<usize> {
    let n = u32::from_ne_bytes(header) as usize;
    if !(1..=8 * 1024 * 1024).contains(&n) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(n)
}

pub async fn read(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    let mut header = [0; 4];
    stream.read_exact(&mut header).await?;
    let mut data = vec![0; length(header)?];
    stream.read_exact(&mut data).await?;
    Ok(data)
}

pub async fn write(stream: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> io::Result<()> {
    stream
        .write_all(&(bytes.len() as u32).to_ne_bytes())
        .await?;
    stream.write_all(bytes).await?;
    stream.flush().await
}
