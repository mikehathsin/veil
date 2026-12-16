use serde::{Deserialize, Serialize};
use windows::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    En,
    Es,
    Pt,
    Fr,
    De,
    Ja,
    ZhHans,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum LanguageSetting {
    #[default]
    Auto,
    En,
    Es,
    Pt,
    Fr,
    De,
    Ja,
    #[serde(rename = "zh-hans")]
    ZhHans,
}

impl LanguageSetting {
    pub fn resolve(self) -> Language {
        match self {
            Self::Auto => detect_system_language(),
            Self::En => Language::En,
            Self::Es => Language::Es,
            Self::Pt => Language::Pt,
            Self::Fr => Language::Fr,
            Self::De => Language::De,
            Self::Ja => Language::Ja,
            Self::ZhHans => Language::ZhHans,
        }
    }
}

pub fn language_from_langid(lang_id: u16) -> Language {
    match lang_id & 0x03FF {
        0x0A => Language::Es,
        0x16 => Language::Pt,
        0x0C => Language::Fr,
        0x07 => Language::De,
        0x11 => Language::Ja,
        0x04 => Language::ZhHans,
        _ => Language::En,
    }
}

pub fn detect_system_language() -> Language {
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    language_from_langid(lang_id)
}

pub struct Strings {
    pub playing: &'static str,
    pub paused_manual: &'static str,
    pub paused_locked: &'static str,
    pub paused_display_off: &'static str,
    pub paused_battery: &'static str,
    pub paused_occluded: &'static str,
    pub paused_generic: &'static str,
    pub starting: &'static str,
    pub no_video_tooltip: &'static str,
    pub error_prefix: &'static str,

    pub pause: &'static str,
    pub resume: &'static str,
    pub open_video: &'static str,
    pub fit_mode: &'static str,
    pub fit_cover: &'static str,
    pub fit_contain: &'static str,
    pub fit_fill: &'static str,
    pub auto_pause: &'static str,
    pub pause_maximized: &'static str,
    pub pause_fullscreen: &'static str,
    pub pause_never: &'static str,
    pub monitor: &'static str,
    pub monitor_fmt_prefix: &'static str,
    pub primary_tag: &'static str,
    pub monitor_mode_single: &'static str,
    pub monitor_mode_duplicate: &'static str,
    pub monitor_mode_span: &'static str,
    pub monitor_mode_per_monitor: &'static str,
    pub pause_on_battery: &'static str,
    pub start_with_windows: &'static str,
    pub language: &'static str,
    pub language_auto: &'static str,
    pub quit: &'static str,

    pub tray_running_balloon: &'static str,
    pub startup_disabled_by_user: &'static str,
    pub startup_disabled_by_policy: &'static str,
    pub dialog_title: &'static str,
    pub dialog_filter_video: &'static str,
    pub dialog_filter_all: &'static str,
    pub fatal_start_failed: &'static str,
    pub fatal_log_label: &'static str,
}

static EN: Strings = Strings {
    playing: "Playing",
    paused_manual: "Paused (Manual)",
    paused_locked: "Paused (Locked)",
    paused_display_off: "Paused (Display Off)",
    paused_battery: "Paused (Battery)",
    paused_occluded: "Paused (App Maximized)",
    paused_generic: "Paused",
    starting: "Veil — Starting...",
    no_video_tooltip: "Veil — No video loaded (right-click to open)",
    error_prefix: "Error",

    pause: "Pause",
    resume: "Resume",
    open_video: "Open Video...",
    fit_mode: "Fit Mode",
    fit_cover: "Cover (Crop to Fill)",
    fit_contain: "Contain (Letterbox)",
    fit_fill: "Fill (Stretch)",
    auto_pause: "Auto-Pause",
    pause_maximized: "Maximized & Fullscreen",
    pause_fullscreen: "Fullscreen Only",
    pause_never: "Never",
    monitor: "Monitor",
    monitor_fmt_prefix: "Monitor",
    primary_tag: " [Primary]",
    monitor_mode_single: "Single Monitor",
    monitor_mode_duplicate: "Duplicate (All Monitors)",
    monitor_mode_span: "Span (Across All Monitors)",
    monitor_mode_per_monitor: "Per-Monitor (Independent)",
    pause_on_battery: "Pause on Battery",
    start_with_windows: "Start with Windows",
    language: "Language",
    language_auto: "Auto (System)",
    quit: "Quit",

    tray_running_balloon: "Running in the system tray. Right-click the icon to choose a video.",
    startup_disabled_by_user: "Startup was disabled in Windows Settings > Apps > Startup.",
    startup_disabled_by_policy: "Startup is blocked by system policy.",
    dialog_title: "Select Live Wallpaper Video",
    dialog_filter_video: "Video Files (*.mp4;*.mkv;*.mov;*.webm;*.wmv)",
    dialog_filter_all: "All Files (*.*)",
    fatal_start_failed: "Veil failed to start",
    fatal_log_label: "Log",
};

static ES: Strings = Strings {
    playing: "Reproduciendo",
    paused_manual: "Pausado (Manual)",
    paused_locked: "Pausado (Bloqueado)",
    paused_display_off: "Pausado (Pantalla apagada)",
    paused_battery: "Pausado (Batería)",
    paused_occluded: "Pausado (Ventana maximizada)",
    paused_generic: "Pausado",
    starting: "Veil — Iniciando...",
    no_video_tooltip: "Veil — Sin video (clic derecho para abrir)",
    error_prefix: "Error",

    pause: "Pausar",
    resume: "Reanudar",
    open_video: "Abrir video...",
    fit_mode: "Ajuste",
    fit_cover: "Cubrir (Recortar para llenar)",
    fit_contain: "Contener (Bandas)",
    fit_fill: "Rellenar (Estirar)",
    auto_pause: "Auto-pausa",
    pause_maximized: "Maximizadas y pantalla completa",
    pause_fullscreen: "Solo pantalla completa",
    pause_never: "Nunca",
    monitor: "Monitor",
    monitor_fmt_prefix: "Monitor",
    primary_tag: " [Principal]",
    monitor_mode_single: "Un solo monitor",
    monitor_mode_duplicate: "Duplicar (todos los monitores)",
    monitor_mode_span: "Extender (todos los monitores)",
    monitor_mode_per_monitor: "Por monitor (independiente)",
    pause_on_battery: "Pausar con batería",
    start_with_windows: "Iniciar con Windows",
    language: "Idioma",
    language_auto: "Automático (Sistema)",
    quit: "Salir",

    tray_running_balloon: "Ejecutándose en la bandeja. Haz clic derecho en el ícono para elegir un video.",
    startup_disabled_by_user: "El inicio automático se desactivó en Configuración de Windows > Aplicaciones > Inicio.",
    startup_disabled_by_policy: "El inicio automático está bloqueado por directiva del sistema.",
    dialog_title: "Seleccionar video de fondo animado",
    dialog_filter_video: "Archivos de video (*.mp4;*.mkv;*.mov;*.webm;*.wmv)",
    dialog_filter_all: "Todos los archivos (*.*)",
    fatal_start_failed: "Veil no pudo iniciar",
    fatal_log_label: "Registro",
};

static PT: Strings = Strings {
    playing: "Reproduzindo",
    paused_manual: "Pausado (Manual)",
    paused_locked: "Pausado (Bloqueado)",
    paused_display_off: "Pausado (Tela desligada)",
    paused_battery: "Pausado (Bateria)",
    paused_occluded: "Pausado (Janela maximizada)",
    paused_generic: "Pausado",
    starting: "Veil — Iniciando...",
    no_video_tooltip: "Veil — Nenhum vídeo carregado (clique direito para abrir)",
    error_prefix: "Erro",

    pause: "Pausar",
    resume: "Retomar",
    open_video: "Abrir vídeo...",
    fit_mode: "Ajuste",
    fit_cover: "Cobrir (Recortar para preencher)",
    fit_contain: "Conter (Faixas)",
    fit_fill: "Preencher (Esticar)",
    auto_pause: "Pausa automática",
    pause_maximized: "Maximizadas e tela cheia",
    pause_fullscreen: "Somente tela cheia",
    pause_never: "Nunca",
    monitor: "Monitor",
    monitor_fmt_prefix: "Monitor",
    primary_tag: " [Principal]",
    monitor_mode_single: "Monitor único",
    monitor_mode_duplicate: "Duplicar (todos os monitores)",
    monitor_mode_span: "Estender (todos os monitores)",
    monitor_mode_per_monitor: "Por monitor (independente)",
    pause_on_battery: "Pausar na bateria",
    start_with_windows: "Iniciar com o Windows",
    language: "Idioma",
    language_auto: "Automático (Sistema)",
    quit: "Sair",

    tray_running_balloon: "Em execução na bandeja do sistema. Clique com o botão direito para escolher um vídeo.",
    startup_disabled_by_user: "A inicialização foi desativada em Configurações do Windows > Aplicativos > Inicialização.",
    startup_disabled_by_policy: "A inicialização está bloqueada pela política do sistema.",
    dialog_title: "Selecionar vídeo do papel de parede",
    dialog_filter_video: "Arquivos de vídeo (*.mp4;*.mkv;*.mov;*.webm;*.wmv)",
    dialog_filter_all: "Todos os arquivos (*.*)",
    fatal_start_failed: "Não foi possível iniciar o Veil",
    fatal_log_label: "Log",
};

static FR: Strings = Strings {
    playing: "Lecture",
    paused_manual: "En pause (Manuel)",
    paused_locked: "En pause (Verrouillé)",
    paused_display_off: "En pause (Écran éteint)",
    paused_battery: "En pause (Batterie)",
    paused_occluded: "En pause (Fenêtre maximisée)",
    paused_generic: "En pause",
    starting: "Veil — Démarrage...",
    no_video_tooltip: "Veil — Aucune vidéo chargée (clic droit pour ouvrir)",
    error_prefix: "Erreur",

    pause: "Pause",
    resume: "Reprendre",
    open_video: "Ouvrir une vidéo...",
    fit_mode: "Mise à l'échelle",
    fit_cover: "Couvrir (Rogner pour remplir)",
    fit_contain: "Contenir (Bandes)",
    fit_fill: "Remplir (Étirer)",
    auto_pause: "Pause automatique",
    pause_maximized: "Fenêtres maximisées et plein écran",
    pause_fullscreen: "Plein écran uniquement",
    pause_never: "Jamais",
    monitor: "Écran",
    monitor_fmt_prefix: "Écran",
    primary_tag: " [Principal]",
    monitor_mode_single: "Écran unique",
    monitor_mode_duplicate: "Dupliquer (tous les écrans)",
    monitor_mode_span: "Étendre (tous les écrans)",
    monitor_mode_per_monitor: "Par écran (indépendant)",
    pause_on_battery: "Mettre en pause sur batterie",
    start_with_windows: "Démarrer avec Windows",
    language: "Langue",
    language_auto: "Automatique (Système)",
    quit: "Quitter",

    tray_running_balloon: "Actif dans la zone de notification. Faites un clic droit sur l'icône pour choisir une vidéo.",
    startup_disabled_by_user: "Le démarrage automatique a été désactivé dans Paramètres Windows > Applications > Démarrage.",
    startup_disabled_by_policy: "Le démarrage automatique est bloqué par une stratégie système.",
    dialog_title: "Sélectionner une vidéo de fond d'écran",
    dialog_filter_video: "Fichiers vidéo (*.mp4;*.mkv;*.mov;*.webm;*.wmv)",
    dialog_filter_all: "Tous les fichiers (*.*)",
    fatal_start_failed: "Échec du démarrage de Veil",
    fatal_log_label: "Journal",
};

static DE: Strings = Strings {
    playing: "Wiedergabe",
    paused_manual: "Pausiert (Manuell)",
    paused_locked: "Pausiert (Gesperrt)",
    paused_display_off: "Pausiert (Display aus)",
    paused_battery: "Pausiert (Akku)",
    paused_occluded: "Pausiert (Fenster maximiert)",
    paused_generic: "Pausiert",
    starting: "Veil — Wird gestartet...",
    no_video_tooltip: "Veil — Kein Video geladen (Rechtsklick zum Öffnen)",
    error_prefix: "Fehler",

    pause: "Pausieren",
    resume: "Fortsetzen",
    open_video: "Video öffnen...",
    fit_mode: "Anpassungsmodus",
    fit_cover: "Füllen (Zuschneiden)",
    fit_contain: "Einpassen (Balken)",
    fit_fill: "Strecken",
    auto_pause: "Auto-Pause",
    pause_maximized: "Maximiert & Vollbild",
    pause_fullscreen: "Nur Vollbild",
    pause_never: "Nie",
    monitor: "Monitor",
    monitor_fmt_prefix: "Monitor",
    primary_tag: " [Primär]",
    monitor_mode_single: "Einzelner Monitor",
    monitor_mode_duplicate: "Duplizieren (alle Monitore)",
    monitor_mode_span: "Erweitern (alle Monitore)",
    monitor_mode_per_monitor: "Pro Monitor (unabhängig)",
    pause_on_battery: "Bei Akkubetrieb pausieren",
    start_with_windows: "Mit Windows starten",
    language: "Sprache",
    language_auto: "Automatisch (System)",
    quit: "Beenden",

    tray_running_balloon: "Läuft im Infobereich. Rechtsklick auf das Symbol, um ein Video zu wählen.",
    startup_disabled_by_user: "Der Autostart wurde in den Windows-Einstellungen > Apps > Autostart deaktiviert.",
    startup_disabled_by_policy: "Der Autostart wird durch eine Systemrichtlinie blockiert.",
    dialog_title: "Video für Live-Hintergrund auswählen",
    dialog_filter_video: "Videodateien (*.mp4;*.mkv;*.mov;*.webm;*.wmv)",
    dialog_filter_all: "Alle Dateien (*.*)",
    fatal_start_failed: "Veil konnte nicht gestartet werden",
    fatal_log_label: "Protokoll",
};

static JA: Strings = Strings {
    playing: "再生中",
    paused_manual: "一時停止 (手動)",
    paused_locked: "一時停止 (ロック中)",
    paused_display_off: "一時停止 (画面オフ)",
    paused_battery: "一時停止 (バッテリー)",
    paused_occluded: "一時停止 (ウィンドウ最大化)",
    paused_generic: "一時停止",
    starting: "Veil — 起動中...",
    no_video_tooltip: "Veil — 動画未読み込み (右クリックで開く)",
    error_prefix: "エラー",

    pause: "一時停止",
    resume: "再開",
    open_video: "動画を開く...",
    fit_mode: "表示モード",
    fit_cover: "カバー (切り抜き表示)",
    fit_contain: "全体表示 (黒帯)",
    fit_fill: "引き伸ばし",
    auto_pause: "自動一時停止",
    pause_maximized: "最大化および全画面",
    pause_fullscreen: "全画面のみ",
    pause_never: "しない",
    monitor: "モニター",
    monitor_fmt_prefix: "モニター",
    primary_tag: " [メイン]",
    monitor_mode_single: "シングルモニター",
    monitor_mode_duplicate: "複製（すべてのモニター）",
    monitor_mode_span: "スパン（全モニターに拡張）",
    monitor_mode_per_monitor: "モニターごと（個別設定）",
    pause_on_battery: "バッテリー駆動時に一時停止",
    start_with_windows: "Windows 起動時に実行",
    language: "言語 (Language)",
    language_auto: "自動 (システム)",
    quit: "終了",

    tray_running_balloon: "システムトレイで実行中です。アイコンを右クリックして動画を選択してください。",
    startup_disabled_by_user: "Windows の設定 > アプリ > スタートアップで自動起動が無効になっています。",
    startup_disabled_by_policy: "システムポリシーによりスタートアップがブロックされています。",
    dialog_title: "ライブ壁紙の動画を選択",
    dialog_filter_video: "動画ファイル (*.mp4;*.mkv;*.mov;*.webm;*.wmv)",
    dialog_filter_all: "すべてのファイル (*.*)",
    fatal_start_failed: "Veil を起動できませんでした",
    fatal_log_label: "ログ",
};

static ZH_HANS: Strings = Strings {
    playing: "正在播放",
    paused_manual: "已暂停 (手动)",
    paused_locked: "已暂停 (已锁屏)",
    paused_display_off: "已暂停 (屏幕关闭)",
    paused_battery: "已暂停 (使用电池)",
    paused_occluded: "已暂停 (窗口最大化)",
    paused_generic: "已暂停",
    starting: "Veil — 正在启动...",
    no_video_tooltip: "Veil — 未加载视频 (右键打开)",
    error_prefix: "错误",

    pause: "暂停",
    resume: "继续",
    open_video: "打开视频...",
    fit_mode: "缩放模式",
    fit_cover: "覆盖 (裁剪填充)",
    fit_contain: "包含 (留黑边)",
    fit_fill: "拉伸填充",
    auto_pause: "自动暂停",
    pause_maximized: "最大化与全屏窗口",
    pause_fullscreen: "仅全屏窗口",
    pause_never: "从不",
    monitor: "显示器",
    monitor_fmt_prefix: "显示器",
    primary_tag: " [主显示器]",
    monitor_mode_single: "单显示器",
    monitor_mode_duplicate: "复制（所有显示器）",
    monitor_mode_span: "跨屏（横跨所有显示器）",
    monitor_mode_per_monitor: "逐显示器（独立设置）",
    pause_on_battery: "使用电池时暂停",
    start_with_windows: "随 Windows 启动",
    language: "语言 (Language)",
    language_auto: "自动 (系统)",
    quit: "退出",

    tray_running_balloon: "正在系统托盘中运行。右键点击图标选择视频。",
    startup_disabled_by_user: "开机启动已在 Windows 设置 > 应用 > 启动 中被禁用。",
    startup_disabled_by_policy: "开机启动已被系统策略阻止。",
    dialog_title: "选择动态壁纸视频",
    dialog_filter_video: "视频文件 (*.mp4;*.mkv;*.mov;*.webm;*.wmv)",
    dialog_filter_all: "所有文件 (*.*)",
    fatal_start_failed: "Veil 启动失败",
    fatal_log_label: "日志",
};

pub fn strings(lang: Language) -> &'static Strings {
    match lang {
        Language::En => &EN,
        Language::Es => &ES,
        Language::Pt => &PT,
        Language::Fr => &FR,
        Language::De => &DE,
        Language::Ja => &JA,
        Language::ZhHans => &ZH_HANS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_primary_langids_correctly() {
        assert_eq!(language_from_langid(0x0409), Language::En);
        assert_eq!(language_from_langid(0x0C0A), Language::Es);
        assert_eq!(language_from_langid(0x2C0A), Language::Es);
        assert_eq!(language_from_langid(0x0416), Language::Pt);
        assert_eq!(language_from_langid(0x040C), Language::Fr);
        assert_eq!(language_from_langid(0x0407), Language::De);
        assert_eq!(language_from_langid(0x0411), Language::Ja);
        assert_eq!(language_from_langid(0x0804), Language::ZhHans);
        assert_eq!(language_from_langid(0x0419), Language::En);
    }

    #[test]
    fn all_language_tables_have_non_empty_strings() {
        for lang in [
            Language::En,
            Language::Es,
            Language::Pt,
            Language::Fr,
            Language::De,
            Language::Ja,
            Language::ZhHans,
        ] {
            let s = strings(lang);
            let fields = [
                s.playing,
                s.paused_manual,
                s.paused_locked,
                s.paused_display_off,
                s.paused_battery,
                s.paused_occluded,
                s.paused_generic,
                s.starting,
                s.no_video_tooltip,
                s.error_prefix,
                s.pause,
                s.resume,
                s.open_video,
                s.fit_mode,
                s.fit_cover,
                s.fit_contain,
                s.fit_fill,
                s.auto_pause,
                s.pause_maximized,
                s.pause_fullscreen,
                s.pause_never,
                s.monitor,
                s.monitor_fmt_prefix,
                s.primary_tag,
                s.monitor_mode_single,
                s.monitor_mode_duplicate,
                s.monitor_mode_span,
                s.monitor_mode_per_monitor,
                s.pause_on_battery,
                s.start_with_windows,
                s.language,
                s.language_auto,
                s.quit,
                s.tray_running_balloon,
                s.startup_disabled_by_user,
                s.startup_disabled_by_policy,
                s.dialog_title,
                s.dialog_filter_video,
                s.dialog_filter_all,
                s.fatal_start_failed,
                s.fatal_log_label,
            ];
            for value in fields {
                assert!(!value.trim().is_empty(), "empty i18n string for {lang:?}");
            }
        }
    }
}
