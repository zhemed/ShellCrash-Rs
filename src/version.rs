//! 版本文件解析：`version`（本机版本号）与 `bin/version`（远端版本清单）。

use crate::conf::Conf;
use crate::ctx::Ctx;
use crate::util;

/// `bin/version` 的结构（远端清单）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteVersion {
    pub singbox_v: String,
    pub versionsh: String,
    pub geoip_v: String,
}

impl RemoteVersion {
    pub fn parse(text: &str) -> Self {
        let conf = Conf::parse(text);
        RemoteVersion {
            singbox_v: conf.get_str("singbox_v").trim().to_string(),
            versionsh: conf.get_str("versionsh").trim().to_string(),
            geoip_v: conf.get_str("GeoIP_v").trim().to_string(),
        }
    }

    pub fn from_file(path: &std::path::Path) -> Self {
        RemoteVersion::parse(&util::read(path).unwrap_or_default())
    }
}

/// 本机版本号（`$CRASHDIR/version`，纯文本一行）。
pub fn local_version(ctx: &Ctx) -> String {
    ctx.local_version()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_remote() {
        let text = "singbox_v=1.13.18\nversionsh=2.0.0\nGeoIP_v=20251205\n";
        let v = RemoteVersion::parse(text);
        assert_eq!(v.singbox_v, "1.13.18");
        assert_eq!(v.versionsh, "2.0.0");
        assert_eq!(v.geoip_v, "20251205");
    }
}
