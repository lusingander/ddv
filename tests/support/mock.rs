use anyhow::{ensure, Result};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    task::JoinHandle,
};

pub struct MockDatabase {
    pub endpoint: String,
    task: Option<JoinHandle<Result<()>>>,
}

impl MockDatabase {
    pub async fn new(responses: Vec<(&'static str, &'static str)>) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let endpoint = format!("http://{}", listener.local_addr()?);
        let task = tokio::spawn(async move {
            for (operation, body) in responses {
                let (mut stream, _) = listener.accept().await?;
                let mut reader = BufReader::new(&mut stream);
                let mut target = String::new();
                let mut content_length = 0;
                loop {
                    let mut line = String::new();
                    ensure!(
                        reader.read_line(&mut line).await? > 0,
                        "incomplete HTTP request"
                    );
                    if line == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("x-amz-target") {
                            target = value.trim().to_owned();
                        } else if name.eq_ignore_ascii_case("content-length") {
                            content_length = value.trim().parse()?;
                        }
                    }
                }
                let mut request_body = vec![0; content_length];
                reader.read_exact(&mut request_body).await?;
                ensure!(
                    target == format!("DynamoDB_20120810.{operation}"),
                    "unexpected request: {target}"
                );

                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-amz-json-1.0\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await?;
            }
            Ok(())
        });
        Ok(Self {
            endpoint,
            task: Some(task),
        })
    }

    pub async fn assert_finished(&mut self) -> Result<()> {
        self.task.as_mut().expect("mock database task").await??;
        self.task = None;
        Ok(())
    }
}

impl Drop for MockDatabase {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}
