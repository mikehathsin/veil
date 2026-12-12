(() => {
  const ZSTACK_STATES = {
    playing: {
      ram: "162.7 MB",
      gpu: "0.7%",
      battery: "Minimal",
      status: "Playing smoothly",
    },
    hibernated: {
      ram: "4.27 MB",
      gpu: "0%",
      battery: "Zero",
      status: "Auto-paused",
    },
  };

  const BENCHMARKS = {
    paused: [
      {
        metric: "Working Set RAM",
        delta: "95.9x less",
        veilVal: 4.27,
        livelyVal: 409.5,
        veilText: "4.27 MB",
        livelyText: "409.50 MB",
      },
      {
        metric: "Private Commit RAM",
        delta: "6.33x less",
        veilVal: 83.48,
        livelyVal: 528.56,
        veilText: "83.48 MB",
        livelyText: "528.56 MB",
      },
      {
        metric: "Dedicated VRAM",
        delta: "9.31x less",
        veilVal: 61.84,
        livelyVal: 575.98,
        veilText: "61.84 MB",
        livelyText: "575.98 MB",
      },
      {
        metric: "Shared GPU Memory",
        delta: "7.57x less",
        veilVal: 4.47,
        livelyVal: 33.85,
        veilText: "4.47 MB",
        livelyText: "33.85 MB",
      },
      {
        metric: "OS Threads",
        delta: "3.53x fewer",
        veilVal: 19,
        livelyVal: 67,
        veilText: "19",
        livelyText: "67",
      },
      {
        metric: "Kernel Handles",
        delta: "2.93x fewer",
        veilVal: 584,
        livelyVal: 1714,
        veilText: "584",
        livelyText: "1,714",
      },
      {
        metric: "Disk Footprint",
        delta: "1,394x smaller (static CRT)",
        veilVal: 0.444,
        livelyVal: 619.39,
        veilText: "0.44 MB",
        livelyText: "619.39 MB",
      },
    ],
    playing: [
      {
        metric: "Working Set RAM",
        delta: "2.45x less",
        veilVal: 162.72,
        livelyVal: 398.6,
        veilText: "162.72 MB",
        livelyText: "398.60 MB",
      },
      {
        metric: "Private Commit RAM",
        delta: "1.43x less",
        veilVal: 341.99,
        livelyVal: 487.62,
        veilText: "341.99 MB",
        livelyText: "487.62 MB",
      },
      {
        metric: "Dedicated VRAM",
        delta: "2.51x less",
        veilVal: 217.51,
        livelyVal: 545.98,
        veilText: "217.51 MB",
        livelyText: "545.98 MB",
      },
      {
        metric: "GPU 3D Engine",
        delta: "1.87x less",
        veilVal: 0.706,
        livelyVal: 1.323,
        veilText: "0.706%",
        livelyText: "1.323%",
      },
      {
        metric: "CPU Usage (12 threads)",
        delta: "1.25x less",
        veilVal: 0.151,
        livelyVal: 0.188,
        veilText: "0.151%",
        livelyText: "0.188%",
      },
      {
        metric: "OS Threads",
        delta: "2.80x fewer",
        veilVal: 25,
        livelyVal: 70,
        veilText: "25",
        livelyText: "70",
      },
      {
        metric: "Kernel Handles",
        delta: "2.67x fewer",
        veilVal: 643,
        livelyVal: 1717,
        veilText: "643",
        livelyText: "1,717",
      },
    ],
  };

  function wireZStackControls() {
    const stage = document.getElementById("zstack-stage");
    const ram = document.getElementById("readout-ram");
    const gpu = document.getElementById("readout-gpu");
    const battery = document.getElementById("readout-battery");
    const status = document.getElementById("readout-status");
    const buttons = document.querySelectorAll("[data-zstate]");

    if (!stage || buttons.length === 0) return;

    buttons.forEach((btn) => {
      btn.addEventListener("click", () => {
        const mode = btn.getAttribute("data-zstate");
        const data = ZSTACK_STATES[mode];
        if (!data) return;

        stage.setAttribute("data-state", mode);
        buttons.forEach((other) => {
          const active = other === btn;
          other.classList.toggle("is-active", active);
          other.setAttribute("aria-pressed", String(active));
        });

        ram.textContent = data.ram;
        gpu.textContent = data.gpu;
        battery.textContent = data.battery;
        status.textContent = data.status;
      });
    });
  }

  function renderBenchmarkRows(mode) {
    const container = document.getElementById("bench-rows");
    const rows = BENCHMARKS[mode];
    if (!container || !rows) return;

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
      title.textContent = row.metric;
      const delta = document.createElement("span");
      delta.className = "bench-delta";
      delta.textContent = row.delta;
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

    renderBenchmarkRows("paused");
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

  function wireCopyButton(buttonId, sourceId, idleLabel) {
    const btn = document.getElementById(buttonId);
    const src = document.getElementById(sourceId);
    if (!btn || !src) return;

    btn.addEventListener("click", async () => {
      const text = src.textContent ? src.textContent.trim() : "";
      if (!text) return;

      try {
        await navigator.clipboard.writeText(text);
        btn.textContent = "Copied";
        window.setTimeout(() => {
          btn.textContent = idleLabel;
        }, 1800);
      } catch {
        btn.textContent = "Select text";
        window.setTimeout(() => {
          btn.textContent = idleLabel;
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
  wireCopyButton("copy-sha-btn", "sha256-value", "Copy SHA-256");
  wireCopyButton("copy-cmd-btn", "ps-verify-cmd", "Copy");
})();
