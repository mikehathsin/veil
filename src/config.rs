use crate::error::{Result, VeilError};
use crate::i18n::LanguageSetting;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum FitMode {
    #[default]
    Cover,
    Contain,
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PausePolicy {
    #[default]
    Maximized,
    Fullscreen,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum GpuPreference {
    #[default]
    Default,
    LowPower,
    HighPerformance,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub video_path: Option<PathBuf>,
    pub fit_mode: FitMode,
    pub pause_policy: PausePolicy,
    pub pause_on_battery: bool,
    pub gpu_preference: GpuPreference,
    pub monitor_index: usize,
    pub language: LanguageSetting,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            video_path: None,
            fit_mode: FitMode::Cover,
            pause_policy: PausePolicy::Maximized,
            pause_on_battery: true,
            gpu_preference: GpuPreference::Default,
            monitor_index: 0,
            language: LanguageSetting::Auto,
        }
    }
}

impl Config {
    pub fn config_path() -> PathBuf {
        if let Ok(appdata) = std::env::var("APPDATA") {
            PathBuf::from(appdata).join("veil").join("config.json")
        } else {
            PathBuf::from("veil_config.json")
        }
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<Config>(&text) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| VeilError::Config(e.to_string()))?;
        fs::write(&path, json)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CliOptions {
    pub video_path: Option<PathBuf>,
    pub fit_mode: Option<FitMode>,
    pub pause_policy: Option<PausePolicy>,
    pub pause_on_battery: Option<bool>,
    pub gpu_preference: Option<GpuPreference>,
    pub monitor_index: Option<usize>,
    pub language: Option<LanguageSetting>,
    pub console: bool,
    pub status_file: Option<PathBuf>,
    pub show_help: bool,
}

pub fn parse_args<I, S>(args: I) -> Result<CliOptions>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut opts = CliOptions::default();
    let mut iter = args.into_iter().skip(1);

    while let Some(arg_raw) = iter.next() {
        let arg = arg_raw.as_ref();
        match arg {
            "-h" | "--help" => {
                opts.show_help = true;
            }
            "--console" => {
                opts.console = true;
            }
            "--fit" => {
                let val = iter
                    .next()
                    .ok_or_else(|| VeilError::Config("Missing value for --fit".into()))?;
                opts.fit_mode = Some(match val.as_ref().to_ascii_lowercase().as_str() {
                    "cover" => FitMode::Cover,
                    "contain" => FitMode::Contain,
                    "fill" => FitMode::Fill,
                    other => return Err(VeilError::Config(format!("Invalid --fit: {other}"))),
                });
            }
            "--pause-mode" => {
                let val = iter
                    .next()
                    .ok_or_else(|| VeilError::Config("Missing value for --pause-mode".into()))?;
                opts.pause_policy = Some(match val.as_ref().to_ascii_lowercase().as_str() {
                    "maximized" => PausePolicy::Maximized,
                    "fullscreen" => PausePolicy::Fullscreen,
                    "never" => PausePolicy::Never,
                    other => {
                        return Err(VeilError::Config(format!("Invalid --pause-mode: {other}")))
                    }
                });
            }
            "--pause-on-battery" => {
                let val = iter.next().ok_or_else(|| {
                    VeilError::Config("Missing value for --pause-on-battery".into())
                })?;
                opts.pause_on_battery = Some(match val.as_ref().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" => true,
                    "false" | "0" | "no" => false,
                    other => {
                        return Err(VeilError::Config(format!(
                            "Invalid --pause-on-battery: {other}"
                        )))
                    }
                });
            }
            "--gpu" => {
                let val = iter
                    .next()
                    .ok_or_else(|| VeilError::Config("Missing value for --gpu".into()))?;
                opts.gpu_preference = Some(match val.as_ref().to_ascii_lowercase().as_str() {
                    "default" => GpuPreference::Default,
                    "low-power" => GpuPreference::LowPower,
                    "high-perf" | "high-performance" => GpuPreference::HighPerformance,
                    other => return Err(VeilError::Config(format!("Invalid --gpu: {other}"))),
                });
            }
            "--monitor" => {
                let val = iter
                    .next()
                    .ok_or_else(|| VeilError::Config("Missing value for --monitor".into()))?;
                let idx = val
                    .as_ref()
                    .parse::<usize>()
                    .map_err(|_| VeilError::Config(format!("Invalid --monitor: {}", val.as_ref())))?;
                opts.monitor_index = Some(idx);
            }
            "--lang" => {
                let val = iter
                    .next()
                    .ok_or_else(|| VeilError::Config("Missing value for --lang".into()))?;
                opts.language = Some(match val.as_ref().to_ascii_lowercase().as_str() {
                    "auto" => LanguageSetting::Auto,
                    "en" => LanguageSetting::En,
                    "es" => LanguageSetting::Es,
                    "pt" => LanguageSetting::Pt,
                    "fr" => LanguageSetting::Fr,
                    "de" => LanguageSetting::De,
                    "ja" => LanguageSetting::Ja,
                    "zh-hans" | "zh" => LanguageSetting::ZhHans,
                    other => return Err(VeilError::Config(format!("Invalid --lang: {other}"))),
                });
            }
            "--status-file" => {
                let val = iter
                    .next()
                    .ok_or_else(|| VeilError::Config("Missing value for --status-file".into()))?;
                opts.status_file = Some(PathBuf::from(val.as_ref()));
            }
            other if other.starts_with('-') => {
                return Err(VeilError::Config(format!("Unknown flag: {other}")));
            }
            path => {
                if opts.video_path.is_some() {
                    return Err(VeilError::Config(format!(
                        "Unexpected extra positional argument: {path}"
                    )));
                }
                opts.video_path = Some(PathBuf::from(path));
            }
        }
    }

    Ok(opts)
}

pub fn apply_cli_overrides(cfg: &mut Config, opts: &CliOptions) {
    if let Some(ref p) = opts.video_path {
        cfg.video_path = Some(p.clone());
    }
    if let Some(fit) = opts.fit_mode {
        cfg.fit_mode = fit;
    }
    if let Some(policy) = opts.pause_policy {
        cfg.pause_policy = policy;
    }
    if let Some(bat) = opts.pause_on_battery {
        cfg.pause_on_battery = bat;
    }
    if let Some(gpu) = opts.gpu_preference {
        cfg.gpu_preference = gpu;
    }
    if let Some(mon) = opts.monitor_index {
        cfg.monitor_index = mon;
    }
    if let Some(lang) = opts.language {
        cfg.language = lang;
    }
}

pub fn help_text() -> &'static str {
    "veil - Ultra-lightweight native Windows live wallpaper engine\n\
     \n\
     USAGE:\n\
       veil [OPTIONS] [VIDEO_PATH]\n\
     \n\
     OPTIONS:\n\
       --fit <cover|contain|fill>                Video scaling mode (default: cover)\n\
       --pause-mode <maximized|fullscreen|never> Auto-pause policy (default: maximized)\n\
       --pause-on-battery <true|false>           Pause when on battery (default: true)\n\
       --gpu <default|low-power|high-perf>       DXGI adapter preference (default: default)\n\
       --monitor <index>                         Target monitor index (default: 0 primary)\n\
       --lang <auto|en|es|pt|fr|de|ja|zh-hans>   UI language (default: auto)\n\
       --console                                 Mirror logs to stderr\n\
       --status-file <path>                      Write JSON telemetry snapshot\n\
       -h, --help                                Show this help\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_cli_full() {
        let args = [
            "veil.exe",
            "C:\\videos\\toads.mp4",
            "--fit",
            "contain",
            "--pause-mode",
            "never",
            "--pause-on-battery",
            "false",
            "--gpu",
            "high-perf",
            "--monitor",
            "1",
            "--lang",
            "es",
            "--console",
            "--status-file",
            "status.json",
        ];
        let opts = parse_args(args).unwrap();
        assert_eq!(opts.video_path, Some(PathBuf::from("C:\\videos\\toads.mp4")));
        assert_eq!(opts.fit_mode, Some(FitMode::Contain));
        assert_eq!(opts.pause_policy, Some(PausePolicy::Never));
        assert_eq!(opts.pause_on_battery, Some(false));
        assert_eq!(opts.gpu_preference, Some(GpuPreference::HighPerformance));
        assert_eq!(opts.monitor_index, Some(1));
        assert_eq!(opts.language, Some(LanguageSetting::Es));
        assert!(opts.console);
        assert_eq!(opts.status_file, Some(PathBuf::from("status.json")));
        assert!(!opts.show_help);
    }

    #[test]
    fn parse_cli_rejects_unknown_flag() {
        let err = parse_args(["veil", "--bogus"]).unwrap_err();
        assert!(err.to_string().contains("Unknown flag"));
    }

    #[test]
    fn config_json_roundtrip() {
        let cfg = Config {
            video_path: Some(PathBuf::from("D:\\wall\\pond.mp4")),
            fit_mode: FitMode::Fill,
            pause_policy: PausePolicy::Fullscreen,
            pause_on_battery: false,
            gpu_preference: GpuPreference::LowPower,
            monitor_index: 2,
            language: LanguageSetting::Pt,
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.video_path, cfg.video_path);
        assert_eq!(back.fit_mode, cfg.fit_mode);
        assert_eq!(back.pause_policy, cfg.pause_policy);
        assert_eq!(back.pause_on_battery, cfg.pause_on_battery);
        assert_eq!(back.gpu_preference, cfg.gpu_preference);
        assert_eq!(back.monitor_index, cfg.monitor_index);
        assert_eq!(back.language, cfg.language);
    }
}
