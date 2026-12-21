//! One S3 client and connection pool for all the transfers in a publisher step.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use object_store::aws::{AmazonS3, AmazonS3Builder};
use object_store::buffered::BufWriter;
use object_store::path::Path;
use object_store::{Attribute, Attributes, ClientOptions, ObjectStoreExt as _, RetryError};
use tokio::io::AsyncWriteExt as _;
use tokio::runtime::{Builder, Runtime};

use crate::store::Store;

// A full package can exceed 100 MB and share the runner's uplink with three other uploads.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(300);

const PART_BYTES: usize = 16 * 1024 * 1024;

pub(crate) struct Bucket {
    client: Arc<AmazonS3>,
    runtime: Runtime,
}

impl Bucket {
    pub(crate) fn open(name: &str, environment: &dyn Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        Self::connect(name, environment, ClientOptions::new().with_timeout(TRANSFER_TIMEOUT))
    }

    fn connect(
        name: &str,
        environment: &dyn Fn(&str) -> Option<String>,
        options: ClientOptions,
    ) -> anyhow::Result<Self> {
        let set = |key: &str| environment(key).with_context(|| format!("a bucket needs {key}, which isn't set"));
        let mut builder = AmazonS3Builder::new()
            .with_bucket_name(name)
            .with_endpoint(set("S3_ENDPOINT")?)
            .with_region(set("S3_REGION")?)
            .with_access_key_id(set("AWS_ACCESS_KEY_ID")?)
            .with_secret_access_key(set("AWS_SECRET_ACCESS_KEY")?)
            .with_client_options(options)
            // One key at a time, so a delete is a DELETE, without a batch request or its checksum.
            .with_disable_bulk_delete(true);
        if let Some(token) = environment("AWS_SESSION_TOKEN") {
            builder = builder.with_token(token);
        }
        let client = builder.build().context("opening the release bucket")?;
        let runtime = Builder::new_current_thread().enable_all().build().context("starting S3 I/O")?;
        Ok(Self { client: Arc::new(client), runtime })
    }

    fn transfer<T>(
        &self,
        operation: &str,
        key: &str,
        request: impl Future<Output = anyhow::Result<T>>,
    ) -> anyhow::Result<T> {
        let start = Instant::now();
        let result = self.runtime.block_on(request);
        let outcome = if result.is_ok() { "ok" } else { "failed" };
        eprintln!("S3 {operation} {key} {outcome} in {} ms", start.elapsed().as_millis());
        result.with_context(|| format!("S3 {operation} {key}"))
    }
}

fn optional<T>(result: object_store::Result<T>) -> object_store::Result<Option<T>> {
    match result {
        Err(object_store::Error::NotFound { .. }) => Ok(None),
        other => other.map(Some),
    }
}

impl Store for Bucket {
    fn get(&self, key: &str) -> anyhow::Result<Option<Vec<u8>>> {
        self.transfer("GET", key, async {
            match self.client.get(&Path::parse(key)?).await {
                Ok(object) => Ok(Some(object.bytes().await?.into())),
                // Only a missing key can start a new feed. A missing bucket also returns HTTP 404.
                Err(object_store::Error::NotFound { ref source, .. })
                    if source
                        .downcast_ref::<RetryError>()
                        .and_then(RetryError::body)
                        .is_some_and(|body| body.contains("<Code>NoSuchKey</Code>")) =>
                {
                    Ok(None)
                }
                Err(error) => Err(error.into()),
            }
        })
    }

    fn size(&self, key: &str) -> anyhow::Result<Option<u64>> {
        self.transfer("HEAD", key, async {
            Ok(optional(self.client.head(&Path::parse(key)?).await)?.map(|meta| meta.size))
        })
    }

    fn put(&self, key: &str, data: Vec<u8>, content_type: &'static str) -> anyhow::Result<()> {
        // Feeds, public downloads and provider lists change in place.
        let attributes =
            Attributes::from_iter([(Attribute::ContentType, content_type), (Attribute::CacheControl, "no-cache")]);
        self.transfer("PUT", key, async {
            let mut writer = BufWriter::with_capacity(self.client.clone(), Path::parse(key)?, PART_BYTES)
                .with_max_concurrency(4)
                .with_attributes(attributes);
            // The writer checks its concurrency limit between writes, so give it one part at a time.
            for part in data.chunks(PART_BYTES) {
                if let Err(error) = writer.write_all(part).await {
                    writer.abort().await.with_context(|| format!("aborting upload after {error}"))?;
                    return Err(error.into());
                }
            }
            // On failure during shutdown the writer aborts the multipart upload itself.
            writer.shutdown().await?;
            Ok(())
        })
    }

    fn copy(&self, from: &str, to: &str) -> anyhow::Result<()> {
        self.transfer("COPY", to, async {
            self.client.copy(&Path::parse(from)?, &Path::parse(to)?).await?;
            Ok(())
        })
        .with_context(|| format!("copying {from} to {to}"))
    }

    fn delete(&self, key: &str) -> anyhow::Result<()> {
        self.transfer("DELETE", key, async {
            optional(self.client.delete(&Path::parse(key)?).await)?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    use std::net::{TcpListener, TcpStream};

    use fetching::serving::{Reply, serve};

    use super::*;

    fn bucket(endpoint: &str) -> Bucket {
        let environment = |key: &str| {
            let value = match key {
                "S3_ENDPOINT" => endpoint,
                "S3_REGION" => "us-west-001",
                "AWS_ACCESS_KEY_ID" => "example",
                "AWS_SECRET_ACCESS_KEY" => "test-secret",
                _ => return None,
            };
            Some(value.to_owned())
        };
        Bucket::connect("releases", &environment, ClientOptions::new().with_allow_http(true)).unwrap()
    }

    #[test]
    fn both_feeds_and_both_signatures_are_in_flight_together() {
        let (held, release) = Reply::file(b"data").held_after(0);
        let names = ["feed", "feed.sig", "staging/feed", "staging/feed.sig"];
        let server = serve(names.map(|name| (format!("releases/{name}"), vec![held.clone()])).into()).unwrap();
        let store = bucket(&server.base);
        let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
        let reading = std::thread::spawn(move || pool.install(|| crate::signed::Signed::candidates(&store, "feed")));

        let together = waiting::thread::up_to(waiting::LIMIT, || server.asked().len() == 4);
        release.now();
        let pairs = reading.join().unwrap().unwrap();
        assert!(together, "timed out waiting for both feeds and both signatures to be in flight together");
        for (_, pair) in pairs {
            let pair = pair.unwrap();
            assert_eq!(pair.file, b"data");
            assert_eq!(pair.signature, b"data");
        }
    }

    #[test]
    fn only_a_missing_key_gives_a_release_an_empty_feed() {
        let server = serve(vec![(
            "releases/feed".into(),
            vec![
                Reply::page_with("404 Not Found", "<Error><Code>NoSuchKey</Code></Error>"),
                Reply::page_with("404 Not Found", "<Error><Code>NoSuchBucket</Code></Error>"),
                Reply::page_with("403 Forbidden", "<Error><Code>AccessDenied</Code></Error>"),
            ],
        )])
        .unwrap();
        let store = bucket(&server.base);
        assert_eq!(store.get("feed").unwrap(), None);
        assert!(store.get("feed").is_err());
        assert!(store.get("feed").is_err());
    }

    #[test]
    fn a_copy_can_fail_after_s3_accepts_the_request() {
        let error = Reply::file("<Error><Code>AccessDenied</Code></Error>");
        let server = serve(vec![("releases/latest".into(), vec![error])]).unwrap();
        assert!(bucket(&server.base).copy("archive", "latest").is_err());
    }

    #[test]
    fn a_refused_part_aborts_the_multipart_upload() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let store = bucket(&format!("http://{}", listener.local_addr().unwrap()));
        let serving = std::thread::spawn(move || {
            let mut stream = BufReader::new(listener.accept().unwrap().0);
            drop(listener);
            let headers = request(&mut stream, "POST /releases/archive?uploads");
            assert!(headers.contains("content-type: application/gzip"));
            assert!(headers.contains("cache-control: no-cache"));
            answer(
                &mut stream,
                "<InitiateMultipartUploadResult><UploadId>test</UploadId></InitiateMultipartUploadResult>",
            );
            let part = request(&mut stream, "PUT /releases/archive?");
            assert!(part.contains("partnumber=1"));
            assert!(part.contains("uploadid=test"));
            let mut bytes = vec![0; PART_BYTES];
            stream.read_exact(&mut bytes).unwrap();
            stream.get_mut().write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").unwrap();
            request(&mut stream, "DELETE /releases/archive?uploadId=test");
            answer(&mut stream, "");
        });

        assert!(store.put("archive", vec![1; PART_BYTES], "application/gzip").is_err());
        serving.join().unwrap();
    }

    #[test]
    fn the_publisher_reuses_the_connection_and_copies_the_archive_without_resending_it() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let store = bucket(&format!("http://{}", listener.local_addr().unwrap()));
        let serving = std::thread::spawn(move || {
            let mut stream = BufReader::new(listener.accept().unwrap().0);
            drop(listener);
            let upload = request(&mut stream, "PUT /releases/builds/0.1.42/linux-arm64/hub.tar.gz");
            assert!(upload.contains("content-type: application/gzip"));
            assert!(upload.contains("cache-control: no-cache"));
            let mut body = [0; 3];
            stream.read_exact(&mut body).unwrap();
            assert_eq!(&body, b"hub");
            answer(&mut stream, "");
            let copy = request(&mut stream, "PUT /releases/latest");
            assert!(copy.contains("x-amz-copy-source: releases/builds/0.1.42/linux-arm64/hub.tar.gz"));
            assert!(!copy.contains("transfer-encoding:"));
            assert!(!copy.contains("content-length:") || copy.contains("content-length: 0"));
            answer(&mut stream, "<CopyObjectResult><ETag>abc</ETag></CopyObjectResult>");
            request(&mut stream, "HEAD /releases/latest");
            answer(&mut stream, "");
            request(&mut stream, "GET /releases/latest");
            answer(&mut stream, "hub");
            request(&mut stream, "DELETE /releases/latest");
            answer(&mut stream, "");
        });

        store.put("builds/0.1.42/linux-arm64/hub.tar.gz", b"hub".to_vec(), "application/gzip").unwrap();
        store.copy("builds/0.1.42/linux-arm64/hub.tar.gz", "latest").unwrap();
        assert_eq!(store.size("latest").unwrap(), Some(0));
        assert_eq!(store.get("latest").unwrap().unwrap(), b"hub");
        store.delete("latest").unwrap();
        serving.join().unwrap();
    }

    fn request(stream: &mut BufReader<TcpStream>, start: &str) -> String {
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert_ne!(stream.read_line(&mut headers).unwrap(), 0);
        }
        assert!(headers.starts_with(start));
        let headers = headers.to_ascii_lowercase();
        assert!(headers.contains("authorization: aws4-hmac-sha256 credential=example/"));
        headers
    }

    fn answer(stream: &mut BufReader<TcpStream>, body: &str) {
        write!(
            stream.get_mut(),
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"abc\"\r\n\
            Last-Modified: Thu, 01 Jan 1970 00:00:00 GMT\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    }
}
