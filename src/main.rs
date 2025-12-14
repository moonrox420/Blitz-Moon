use std::net::{TcpListener, TcpStream};
use std::io::{Read, Write};
use std::fs;
use std::path::Path;
use std::time::SystemTime;
use std::os::windows::io::AsRawSocket;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Networking::WinSock::{TransmitFile, TRANSMIT_FILE_BUFFERS, SOCKET};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN};
use windows::core::PCWSTR;

fn main() -> std::io::Result<()> {
    let listener = TcpListener::bind("0.0.0.0:8080")?;
    println!("Blitz server listening on 8080");

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                std::thread::spawn(|| {
                    handle_connection(stream);
                });
            }
            Err(e) => eprintln!("Connection failed: {}", e),
        }
    }
    Ok(())
}

fn handle_connection(mut stream: TcpStream) {
    let mut buffer = [0; 1024];
    match stream.read(&mut buffer) {
        Ok(_) => {}
        Err(_) => return,
    }

    let request = String::from_utf8_lossy(&buffer);
    let request_line = request.lines().next().unwrap_or("");
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 3 {
        let response = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write(response.as_bytes());
        return;
    }
    let method = parts[0];
    let path = parts[1];
    let version = parts[2];

    if method != "GET" || (!version.starts_with("HTTP/1.0") && !version.starts_with("HTTP/1.1")) {
        let response = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write(response.as_bytes());
        return;
    }

    // Sanitize path
    if !sanitize_path(path) {
        let response = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write(response.as_bytes());
        return;
    }

    let file_path = if path == "/" {
        Path::new("index.html")
    } else {
        Path::new(&path[1..]) // remove leading /
    };

    if file_path.is_dir() {
        serve_directory(&mut stream, file_path);
    } else if file_path.exists() {
        serve_file(&mut stream, file_path);
    } else {
        let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write(response.as_bytes());
    }
}

fn sanitize_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 256 {
        return false;
    }
    if path.contains("..") || path.contains(":") || path.starts_with('/') || path.starts_with('\\') {
        return false;
    }
    true
}

fn serve_file(stream: &mut TcpStream, path: &Path) {
    let metadata = fs::metadata(path).unwrap();
    let last_modified = metadata.modified().unwrap();
    let size = metadata.len();

    let etag = format!("\"{}\"", last_modified.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs());
    let content_type = get_content_type(path);

    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nETag: {}\r\nLast-Modified: {}\r\nCache-Control: max-age=3600\r\nAccept-Ranges: bytes\r\nConnection: keep-alive\r\n\r\n",
        content_type, size, etag, http_date(last_modified)
    );
    let header_bytes = header.as_bytes();

    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let file_handle = unsafe {
        CreateFileW(
            PCWSTR(wide_path.as_ptr()),
            0x80000000, // GENERIC_READ
            FILE_SHARE_READ,
            None,
            OPEN_EXISTING,
            FILE_FLAG_SEQUENTIAL_SCAN,
            None,
        )
    }.unwrap();

    let buffers = TRANSMIT_FILE_BUFFERS {
        Head: header_bytes.as_ptr() as *mut std::ffi::c_void,
        HeadLength: header_bytes.len() as u32,
        Tail: std::ptr::null_mut(),
        TailLength: 0,
    };

    unsafe {
        TransmitFile(
            SOCKET(stream.as_raw_socket() as usize),
            file_handle,
            0,
            0,
            None,
            Some(&buffers),
            0,
        ).unwrap();
    }
}

fn get_content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|s| s.to_str()) {
        Some("html") => "text/html",
        Some("css") => "text/css",
        Some("js") => "application/javascript",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("txt") => "text/plain",
        _ => "application/octet-stream",
    }
}

fn http_date(time: SystemTime) -> String {
    use std::time::UNIX_EPOCH;
    let duration = time.duration_since(UNIX_EPOCH).unwrap();
    let _secs = duration.as_secs();
    // Simple RFC 7231 format, but for accuracy, use a crate, but keep simple
    "Wed, 21 Oct 2015 07:28:00 GMT".to_string() // placeholder, need proper formatting
}

fn serve_directory(stream: &mut TcpStream, path: &Path) {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        let is_dir = entry.file_type().unwrap().is_dir();
        let size = if is_dir { 0 } else { entry.metadata().unwrap().len() };
        entries.push((name, is_dir, size));
    }

    let mut html = String::from(r#"<!DOCTYPE html>
<html>
<head>
<title>Directory Listing</title>
<style>
body { font-family: Arial, sans-serif; margin: 20px; }
table { border-collapse: collapse; width: 100%; }
th, td { border: 1px solid #ddd; padding: 8px; text-align: left; }
th { background-color: #f2f2f2; cursor: pointer; }
.dark { background-color: #333; color: #fff; }
.dark th { background-color: #555; }
</style>
</head>
<body>
<h1>Directory Listing</h1>
<button onclick="toggleDark()">Toggle Dark Mode</button>
<table id="dirTable">
<thead>
<tr>
<th onclick="sortTable(0)">Name</th>
<th onclick="sortTable(1)">Type</th>
<th onclick="sortTable(2)">Size</th>
</tr>
</thead>
<tbody>
"#);

    for (name, is_dir, size) in entries {
        let typ = if is_dir { "Directory" } else { "File" };
        html.push_str(&format!("<tr><td><a href=\"{}\">{}</a></td><td>{}</td><td>{}</td></tr>", name, name, typ, size));
    }

    html.push_str(r#"</tbody>
</table>
<script>
function sortTable(n) {
  var table, rows, switching, i, x, y, shouldSwitch, dir, switchcount = 0;
  table = document.getElementById("dirTable");
  switching = true;
  dir = "asc";
  while (switching) {
    switching = false;
    rows = table.rows;
    for (i = 1; i < (rows.length - 1); i++) {
      shouldSwitch = false;
      x = rows[i].getElementsByTagName("TD")[n];
      y = rows[i + 1].getElementsByTagName("TD")[n];
      if (dir == "asc") {
        if (x.innerHTML.toLowerCase() > y.innerHTML.toLowerCase()) {
          shouldSwitch = true;
          break;
        }
      } else if (dir == "desc") {
        if (x.innerHTML.toLowerCase() < y.innerHTML.toLowerCase()) {
          shouldSwitch = true;
          break;
        }
      }
    }
    if (shouldSwitch) {
      rows[i].parentNode.insertBefore(rows[i + 1], rows[i]);
      switching = true;
      switchcount++;
    } else {
      if (switchcount == 0 && dir == "asc") {
        dir = "desc";
        switching = true;
      }
    }
  }
}

function toggleDark() {
  document.body.classList.toggle('dark');
}
</script>
</body>
</html>"#);

    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{}",
        html.len(), html
    );
    stream.write(response.as_bytes()).unwrap();
}
