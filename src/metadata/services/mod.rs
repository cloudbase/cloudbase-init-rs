//! Mirrors `cloudbaseinit.metadata.services`.

pub mod azureservice;
pub mod base;
pub mod baseconfigdrive;
pub mod baseopenstackservice;
pub mod cloudstack;
pub mod configdrive;
pub mod ec2service;
pub mod gceservice;
pub mod http;
pub mod httpservice;
pub mod maasservice;
pub mod nocloudservice;
pub mod opennebulaservice;
pub mod oraclecloudservice;
pub mod osconfigdrive;
pub mod ovfservice;
pub mod packet;
pub mod vmwareguestinfoservice;

/// Normalize a POSIX path like `posixpath.normpath`.
pub fn posix_normpath(path: &str) -> String {
    let is_abs = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for comp in path.split('/') {
        match comp {
            "" | "." => {}
            ".." => {
                if let Some(last) = parts.last() {
                    if *last != ".." {
                        parts.pop();
                    } else if !is_abs {
                        parts.push("..");
                    }
                } else if !is_abs {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let mut out = String::new();
    if is_abs {
        out.push('/');
    }
    out.push_str(&parts.join("/"));
    if out.is_empty() {
        out.push('.');
    }
    out
}

/// Join POSIX path components like `posixpath.join`.
pub fn posix_join(parts: &[&str]) -> String {
    let mut result = String::new();
    for part in parts {
        if part.is_empty() {
            continue;
        }
        if part.starts_with('/') || result.is_empty() {
            result = part.to_string();
        } else if result.ends_with('/') {
            result.push_str(part);
        } else {
            result.push('/');
            result.push_str(part);
        }
    }
    result
}

/// Join and normalize in one step (mirrors
/// `posixpath.normpath(posixpath.join(...))`).
pub fn posix_join_norm(parts: &[&str]) -> String {
    posix_normpath(&posix_join(parts))
}
