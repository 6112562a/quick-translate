use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use windows_sys::Win32::Security::Credentials::*;
pub const NAMES: [&str; 6] = ["DeepSeek", "阿里百炼", "OpenAI", "自定义", "", "百度翻译"];
pub const MODES: [&str; 6] = [
    "通用翻译",
    "技术文档",
    "商务办公",
    "日常口语",
    "英文润色",
    "自定义",
];
pub const BAIDU: usize = 5;
pub const SERVICES: [usize; 5] = [0, 1, 2, 3, BAIDU];
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Profile {
    pub url: String,
    pub model: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub baidu_app_id: String,
    #[serde(default)]
    pub tab_position: Option<(i32, i32)>,
    #[serde(default = "study_default")]
    pub study: bool,
    pub profiles: [Profile; 4],
    pub active: usize,
    pub mode: usize,
    pub prompt: String,
}
fn study_default() -> bool {
    true
}
impl Default for Config {
    fn default() -> Self {
        Self {
            baidu_app_id: String::new(),
            tab_position: None,
            study: study_default(),
            profiles: [
                ("https://api.deepseek.com", "deepseek-flash"),
                (
                    "https://dashscope.aliyuncs.com/compatible-mode/v1",
                    "qwen-plus",
                ),
                ("https://api.openai.com/v1", "gpt-5-mini"),
                ("", ""),
            ]
            .map(|(url, model)| Profile {
                url: url.into(),
                model: model.into(),
            }),
            active: 0,
            mode: 0,
            prompt: "保持原文语气，使用简洁、自然的表达。".into(),
        }
    }
}
impl Config {
    pub fn uses_ai(&self) -> bool {
        self.active < self.profiles.len()
    }

    pub fn profile(&self, id: usize) -> Profile {
        if id == BAIDU {
            Profile {
                url: self.baidu_app_id.clone(),
                model: String::new(),
            }
        } else {
            self.profiles[id].clone()
        }
    }
    pub(crate) fn data_path(file: &str) -> Result<PathBuf, String> {
        Ok(
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("无法定位本地配置目录")?)
                .join("QuickTranslate")
                .join(file),
        )
    }
    pub fn load() -> Result<Self, String> {
        let path = Self::data_path("config.json")?;
        if !path.exists() {
            return Ok(Self::default());
        }
        Self::decode(&fs::read(path).map_err(|_| "无法读取配置")?)
    }
    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut cfg: Self =
            serde_json::from_slice(bytes).map_err(|_| "配置格式异常，请重新设置")?;
        // Version 0.5.0 used slot 4 for the retired offline phrase list.
        if cfg.active == 4 {
            cfg.active = Self::default().active;
        }
        if !SERVICES.contains(&cfg.active) || cfg.mode >= MODES.len() {
            return Err("配置选项无效".into());
        }
        Ok(cfg)
    }
    pub fn save(&self) -> Result<(), String> {
        let path = Self::data_path("config.json")?;
        fs::create_dir_all(path.parent().unwrap()).map_err(|_| "无法创建配置目录")?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap()).map_err(|_| "无法写入配置")?;
        fs::rename(tmp, path).map_err(|_| "无法更新配置文件".into())
    }
}
impl Profile {
    pub fn baidu_app_id(&self) -> Result<&str, String> {
        let id = self.url.trim();
        if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err("请填写百度通用文本翻译的数字 APP ID".into());
        }
        Ok(id)
    }
    pub fn endpoint(&self) -> Result<String, String> {
        if self.model.trim().is_empty() {
            return Err("请填写模型名称".into());
        }
        let base = self.url.trim().trim_end_matches('/');
        let u = reqwest::Url::parse(base).map_err(|_| "请填写完整的 API 地址")?;
        if !u.username().is_empty()
            || u.password().is_some()
            || u.query().is_some()
            || u.fragment().is_some()
            || u.host().is_none()
            || base.len() > 1000
        {
            return Err("地址不能包含账号、参数或片段".into());
        }
        if u.scheme() != "https"
            && !(u.scheme() == "http"
                && matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")))
        {
            return Err("仅允许 HTTPS 或本机 HTTP 接口".into());
        }
        let path = u.path().trim_end_matches('/');
        if path.ends_with("/chat/completions") {
            Ok(base.into())
        } else {
            Ok(format!("{base}/chat/completions"))
        }
    }
    fn target(&self, id: usize) -> Result<Vec<u16>, String> {
        if id == BAIDU {
            return Ok(format!("QuickTranslate/Baidu/{}\0", self.baidu_app_id()?)
                .encode_utf16()
                .collect());
        }
        // Credential names are case insensitive, URL paths may be case sensitive.
        let suffix: String = self
            .endpoint()?
            .bytes()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(format!("QuickTranslate/{id}/{suffix}\0")
            .encode_utf16()
            .collect())
    }
    pub fn secret(&self, id: usize) -> Result<String, String> {
        let name = self.target(id)?;
        let mut ptr = std::ptr::null_mut();
        unsafe {
            if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
                if id == BAIDU {
                    return Err("请在设置中填写此 APP ID 的百度翻译密钥".into());
                }
                return Err("请先在设置中填写此地址的 API Key".into());
            }
            let entry = &*ptr;
            let key = if entry.CredentialBlobSize > 0 && !entry.CredentialBlob.is_null() {
                String::from_utf8(
                    std::slice::from_raw_parts(
                        entry.CredentialBlob,
                        entry.CredentialBlobSize as usize,
                    )
                    .to_vec(),
                )
                .ok()
            } else {
                None
            };
            CredFree(ptr.cast());
            key.ok_or("请重新保存密钥".into())
        }
    }
    pub fn store(&self, id: usize, key: &str) -> Result<(), String> {
        let mut name = self.target(id)?;
        let mut user: Vec<u16> = "QuickTranslate\0".encode_utf16().collect();
        if key.len() > 2560 || key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("密钥格式或长度有误".into());
        }
        let entry = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: user.as_mut_ptr(),
            CredentialBlobSize: key.len() as u32,
            CredentialBlob: key.as_ptr().cast_mut(),
            ..Default::default()
        };
        if unsafe { CredWriteW(&entry, 0) } == 0 {
            return Err("写入 Windows 凭据管理器失败".into());
        }
        Ok(())
    }
}
#[test]
#[ignore = "uses a temporary local Windows credential"]
fn temporary_credential() {
    let p = Profile {
        url: format!("https://test.invalid/{}", std::process::id()),
        model: "test".into(),
    };
    let name = p.target(99).unwrap();
    p.store(99, "test-only-token").unwrap();
    let value = p.secret(99);
    assert_ne!(
        unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) },
        0
    );
    assert_eq!(value.unwrap(), "test-only-token");
    assert!(p.secret(99).is_err());
}
#[test]
fn endpoint_isolation() {
    let mut p = Config::default().profiles[0].clone();
    let old = p.target(0).unwrap();
    p.url.push_str("/chat/completions");
    assert_eq!(old, p.target(0).unwrap());
    assert_ne!(old, p.target(1).unwrap());
    p.url = "https://example.org/v1".into();
    assert_ne!(old, p.target(0).unwrap());
    for u in [
        "http://example.org",
        "https://a:b@example.org",
        "https://example.org/?key=x",
    ] {
        p.url = u.into();
        assert!(p.endpoint().is_err())
    }
}

#[test]
fn upgrade_legacy_settings() {
    let mut previous = serde_json::to_value(Config::default()).unwrap();
    previous.as_object_mut().unwrap().remove("study");
    previous["active"] = serde_json::json!(2);
    let cfg = Config::decode(&serde_json::to_vec(&previous).unwrap()).unwrap();
    assert!(cfg.study);
    assert_eq!(cfg.active, 2);
    previous["active"] = serde_json::json!(4);
    assert_eq!(
        Config::decode(&serde_json::to_vec(&previous).unwrap())
            .unwrap()
            .active,
        0
    );
}
