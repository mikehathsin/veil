(() => {
  const SUPPORTED = ["en", "es", "pt", "fr", "de", "ja", "zh-Hans"];
  const STORAGE_KEY = "veil_lang";
  const listeners = new Set();

  const TRANSLATIONS = window.VEIL_I18N_DICTS || {};

  function normalizeLang(raw) {
    if (!raw || typeof raw !== "string") return null;
    const lower = raw.trim().toLowerCase();
    if (!lower) return null;
    if (lower.startsWith("es")) return "es";
    if (lower.startsWith("pt")) return "pt";
    if (lower.startsWith("fr")) return "fr";
    if (lower.startsWith("de")) return "de";
    if (lower.startsWith("ja")) return "ja";
    if (lower.startsWith("zh")) return "zh-Hans";
    if (lower.startsWith("en")) return "en";
    return SUPPORTED.includes(raw) ? raw : null;
  }

  function detectInitialLang() {
    const params = new URLSearchParams(window.location.search);
    const queryLang = normalizeLang(params.get("lang"));
    if (queryLang) return queryLang;

    try {
      const saved = normalizeLang(window.localStorage.getItem(STORAGE_KEY));
      if (saved) return saved;
    } catch {
      // Ignore storage access failures in private mode
    }

    const navList = Array.isArray(navigator.languages) && navigator.languages.length > 0
      ? navigator.languages
      : [navigator.language];
    for (const candidate of navList) {
      const hit = normalizeLang(candidate);
      if (hit) return hit;
    }
    return "en";
  }

  let currentLang = detectInitialLang();

  function t(key) {
    const pack = TRANSLATIONS[currentLang] || TRANSLATIONS.en;
    if (Object.prototype.hasOwnProperty.call(pack, key)) return pack[key];
    return TRANSLATIONS.en[key] || key;
  }

  function applyTranslations() {
    document.documentElement.lang = currentLang;

    const isPrivacy = document.body && document.body.dataset.page === "privacy";
    document.title = t(isPrivacy ? "priv_title" : "meta_title");
    const descMeta = document.querySelector('meta[name="description"]');
    if (descMeta) {
      descMeta.setAttribute("content", t(isPrivacy ? "priv_desc" : "meta_desc"));
    }

    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const key = el.getAttribute("data-i18n");
      if (key) el.textContent = t(key);
    });

    document.querySelectorAll("[data-i18n-html]").forEach((el) => {
      const key = el.getAttribute("data-i18n-html");
      if (key) el.innerHTML = t(key);
    });

    const select = document.getElementById("lang-select");
    if (select && select.value !== currentLang) {
      select.value = currentLang;
    }
  }

  function setLang(lang, persist = true) {
    const normalized = normalizeLang(lang) || "en";
    currentLang = normalized;
    if (persist) {
      try {
        window.localStorage.setItem(STORAGE_KEY, currentLang);
      } catch {
        // Ignore storage failures
      }
    }
    applyTranslations();
    listeners.forEach((fn) => fn(currentLang));
  }

  function wireSelector() {
    const select = document.getElementById("lang-select");
    if (!select) return;
    select.value = currentLang;
    select.addEventListener("change", (event) => {
      setLang(event.target.value, true);
    });
  }

  window.VEIL_I18N = {
    getLang: () => currentLang,
    setLang,
    t,
    onChange: (fn) => listeners.add(fn),
  };

  applyTranslations();
  wireSelector();
})();
