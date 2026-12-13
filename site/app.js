(() => {
  const t = (key) => (window.VEIL_I18N ? window.VEIL_I18N.t(key) : key);

  const ZSTACK_VALUES = {
    playing: {
      ram: "162.7 MB",
      gpu: "0.7%",
      batteryKey: "z_play_battery",
      statusKey: "z_play_status",
    },
    hibernated: {
      ram: "4.27 MB",
      gpu: "0%",
      batteryKey: "z_idle_battery",
      statusKey: "z_idle_status",
    },
  };

  const BENCHMARKS = {
    paused: [
      {
        metricKey: "bm_ws_ram",
        deltaKey: "bd_95_less",
        veilVal: 4.27,
        livelyVal: 409.5,
        veilText: "4.27 MB",
        livelyText: "409.50 MB",
      },
      {
        metricKey: "bm_commit_ram",
        deltaKey: "bd_633_less",
        veilVal: 83.48,
        livelyVal: 528.56,
        veilText: "83.48 MB",
        livelyText: "528.56 MB",
      },
      {
        metricKey: "bm_vram",
        deltaKey: "bd_931_less",
        veilVal: 61.84,
        livelyVal: 575.98,
        veilText: "61.84 MB",
        livelyText: "575.98 MB",
      },
      {
        metricKey: "bm_shared_gpu",
        deltaKey: "bd_757_less",
        veilVal: 4.47,
        livelyVal: 33.85,
        veilText: "4.47 MB",
        livelyText: "33.85 MB",
      },
      {
        metricKey: "bm_threads",
        deltaKey: "bd_353_fewer",
        veilVal: 19,
        livelyVal: 67,
        veilText: "19",
        livelyText: "67",
      },
      {
        metricKey: "bm_handles",
        deltaKey: "bd_293_fewer",
        veilVal: 584,
        livelyVal: 1714,
        veilText: "584",
        livelyText: "1,714",
      },
      {
        metricKey: "bm_disk",
        deltaKey: "bd_1394_small",
        veilVal: 0.444,
        livelyVal: 619.39,
        veilText: "0.44 MB",
        livelyText: "619.39 MB",
      },
    ],
    playing: [
      {
        metricKey: "bm_ws_ram",
        deltaKey: "bd_245_less",
        veilVal: 162.72,
        livelyVal: 398.6,
        veilText: "162.72 MB",
        livelyText: "398.60 MB",
      },
      {
        metricKey: "bm_commit_ram",
        deltaKey: "bd_143_less",
        veilVal: 341.99,
        livelyVal: 487.62,
        veilText: "341.99 MB",
        livelyText: "487.62 MB",
      },
      {
        metricKey: "bm_vram",
        deltaKey: "bd_251_less",
        veilVal: 217.51,
        livelyVal: 545.98,
        veilText: "217.51 MB",
        livelyText: "545.98 MB",
      },
      {
        metricKey: "bm_gpu_3d",
        deltaKey: "bd_187_less",
        veilVal: 0.706,
        livelyVal: 1.323,
        veilText: "0.706%",
        livelyText: "1.323%",
      },
      {
        metricKey: "bm_cpu",
        deltaKey: "bd_125_less",
        veilVal: 0.151,
        livelyVal: 0.188,
        veilText: "0.151%",
        livelyText: "0.188%",
      },
      {
        metricKey: "bm_threads",
        deltaKey: "bd_280_fewer",
        veilVal: 25,
        livelyVal: 70,
        veilText: "25",
        livelyText: "70",
      },
      {
        metricKey: "bm_handles",
        deltaKey: "bd_267_fewer",
        veilVal: 643,
        livelyVal: 1717,
        veilText: "643",
        livelyText: "1,717",
      },
    ],
  };

  let currentZMode = "playing";
  let currentBenchMode = "paused";

  function applyZStackState(mode) {
    const stage = document.getElementById("zstack-stage");
    const ram = document.getElementById("readout-ram");
    const gpu = document.getElementById("readout-gpu");
    const battery = document.getElementById("readout-battery");
    const status = document.getElementById("readout-status");
    const data = ZSTACK_VALUES[mode];
    if (!stage || !data) return;

    currentZMode = mode;
    stage.setAttribute("data-state", mode);
    ram.textContent = data.ram;
    gpu.textContent = data.gpu;
    battery.textContent = t(data.batteryKey);
    status.textContent = t(data.statusKey);
  }

  function wireZStackControls() {
    const stage = document.getElementById("zstack-stage");
    const buttons = document.querySelectorAll("[data-zstate]");
    if (!stage || buttons.length === 0) return;

    applyZStackState(currentZMode);
    buttons.forEach((btn) => {
      btn.addEventListener("click", () => {
        const mode = btn.getAttribute("data-zstate");
        if (!ZSTACK_VALUES[mode]) return;

        buttons.forEach((other) => {
          const active = other === btn;
          other.classList.toggle("is-active", active);
          other.setAttribute("aria-pressed", String(active));
        });
        applyZStackState(mode);
      });
    });
  }

  function renderBenchmarkRows(mode) {
    const container = document.getElementById("bench-rows");
    const rows = BENCHMARKS[mode];
    if (!container || !rows) return;

    currentBenchMode = mode;
    container.replaceChildren();
    rows.forEach((row) => {
      const maxVal = Math.max(row.veilVal, row.livelyVal, 0.001);
      const veilPct = Math.max(1.5, Math.round((row.veilVal / maxVal) * 1000) / 10);
      const livelyPct = Math.max(1.5, Math.round((row.livelyVal / maxVal) * 1000) / 10);

      const card = document.createElement("div");
      card.className = "bench-row";

      const head = document.createElement("div");
      head.className = "bench-row-head";
      const title = document.createElement("span");
      title.className = "bench-metric";
      title.textContent = t(row.metricKey);
      const delta = document.createElement("span");
      delta.className = "bench-delta";
      delta.textContent = t(row.deltaKey);
      head.append(title, delta);

      const veilTrack = document.createElement("div");
      veilTrack.className = "bar-track-row";
      const veilLbl = document.createElement("span");
      veilLbl.className = "bar-label bar-label-veil";
      veilLbl.textContent = "Veil";
      const veilRail = document.createElement("div");
      veilRail.className = "bar-rail";
      const veilFill = document.createElement("div");
      veilFill.className = "bar-fill bar-fill-veil";
      veilFill.style.width = `${veilPct}%`;
      veilRail.append(veilFill);
      const veilVal = document.createElement("span");
      veilVal.className = "bar-val";
      veilVal.textContent = row.veilText;
      veilTrack.append(veilLbl, veilRail, veilVal);

      const livelyTrack = document.createElement("div");
      livelyTrack.className = "bar-track-row";
      const livelyLbl = document.createElement("span");
      livelyLbl.className = "bar-label";
      livelyLbl.textContent = "Lively";
      const livelyRail = document.createElement("div");
      livelyRail.className = "bar-rail";
      const livelyFill = document.createElement("div");
      livelyFill.className = "bar-fill bar-fill-lively";
      livelyFill.style.width = `${livelyPct}%`;
      livelyRail.append(livelyFill);
      const livelyVal = document.createElement("span");
      livelyVal.className = "bar-val";
      livelyVal.textContent = row.livelyText;
      livelyTrack.append(livelyLbl, livelyRail, livelyVal);

      card.append(head, veilTrack, livelyTrack);
      container.append(card);
    });
  }

  function wireBenchmarkTabs() {
    const tabs = document.querySelectorAll("[data-bench]");
    if (tabs.length === 0) return;

    renderBenchmarkRows(currentBenchMode);
    tabs.forEach((tab) => {
      tab.addEventListener("click", () => {
        const mode = tab.getAttribute("data-bench");
        if (!BENCHMARKS[mode]) return;

        tabs.forEach((other) => {
          const active = other === tab;
          other.classList.toggle("is-active", active);
          other.setAttribute("aria-selected", String(active));
        });
        renderBenchmarkRows(mode);
      });
    });
  }

  function wireCopyButton(buttonId, sourceId, idleKey) {
    const btn = document.getElementById(buttonId);
    const src = document.getElementById(sourceId);
    if (!btn || !src) return;

    btn.addEventListener("click", async () => {
      const text = src.textContent ? src.textContent.trim() : "";
      if (!text) return;

      try {
        await navigator.clipboard.writeText(text);
        btn.textContent = t("copied");
        window.setTimeout(() => {
          btn.textContent = t(idleKey);
        }, 1800);
      } catch {
        btn.textContent = t("select_text");
        window.setTimeout(() => {
          btn.textContent = t(idleKey);
        }, 1800);
      }
    });
  }

  function wireMobileNav() {
    const toggle = document.getElementById("menu-toggle");
    const nav = document.getElementById("site-nav");
    if (!toggle || !nav) return;

    const closeNav = () => {
      nav.classList.remove("is-open");
      toggle.classList.remove("is-open");
      toggle.setAttribute("aria-expanded", "false");
    };

    toggle.addEventListener("click", () => {
      const open = !nav.classList.contains("is-open");
      nav.classList.toggle("is-open", open);
      toggle.classList.toggle("is-open", open);
      toggle.setAttribute("aria-expanded", String(open));
    });

    nav.querySelectorAll("a").forEach((link) => {
      link.addEventListener("click", closeNav);
    });

    document.addEventListener("keydown", (event) => {
      if (event.key === "Escape") closeNav();
    });

    window.addEventListener("resize", () => {
      if (window.innerWidth > 768) closeNav();
    });
  }

  wireMobileNav();
  wireZStackControls();
  wireBenchmarkTabs();
  wireCopyButton("copy-sha-btn", "sha256-value", "copy_sha");
  wireCopyButton("copy-cmd-btn", "ps-verify-cmd", "copy_cmd");

  if (window.VEIL_I18N) {
    window.VEIL_I18N.onChange(() => {
      applyZStackState(currentZMode);
      renderBenchmarkRows(currentBenchMode);
    });
  }
})();
