use std::path::Path;
pub(crate) fn json_path(path: &Path) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;

        percent_encode_path(path.as_os_str().as_bytes())
    }

    #[cfg(not(unix))]
    {
        normalize_relative_path(path)
    }
}

#[cfg(unix)]
fn percent_encode_path(bytes: &[u8]) -> String {
    let mut output = String::new();
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'/' {
            output.push('/');
            index += 1;
            continue;
        }

        if bytes[index] == b'%' || bytes[index] == b'\\' {
            push_percent_encoded(&mut output, bytes[index]);
            index += 1;
            continue;
        }

        match std::str::from_utf8(&bytes[index..]) {
            Ok(valid) => {
                for character in valid.chars() {
                    if character == '%' || character == '\\' {
                        push_percent_encoded(&mut output, character as u8);
                    } else {
                        output.push(character);
                    }
                }
                break;
            }
            Err(error) => {
                let valid_up_to = error.valid_up_to();
                if valid_up_to > 0 {
                    let valid = std::str::from_utf8(&bytes[index..index + valid_up_to])
                        .expect("UTF-8 prefix should be valid");
                    for character in valid.chars() {
                        if character == '%' || character == '\\' {
                            push_percent_encoded(&mut output, character as u8);
                        } else {
                            output.push(character);
                        }
                    }
                    index += valid_up_to;
                } else {
                    push_percent_encoded(&mut output, bytes[index]);
                    index += 1;
                }
            }
        }
    }

    output
}

#[cfg(unix)]
fn push_percent_encoded(output: &mut String, byte: u8) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";

    output.push('%');
    output.push(HEX[(byte >> 4) as usize] as char);
    output.push(HEX[(byte & 0x0F) as usize] as char);
}

#[cfg(all(test, unix))]
mod tests {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    use std::path::PathBuf;

    use super::json_path;

    #[test]
    fn json_paths_encode_non_utf8_and_percent_bytes_losslessly() {
        let path = PathBuf::from(OsString::from_vec(b"dir/mod%\\\xFF.rs".to_vec()));

        assert_eq!(json_path(&path), "dir/mod%25%5C%FF.rs");
    }
}

pub(crate) fn normalize_relative_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
