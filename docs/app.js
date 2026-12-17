(function () {
  var LANG_KEY = "aksera-site-lang";
  var RELEASE_CACHE_KEY = "aksera-site-release-v1";
  var CACHE_TTL_MS = 15 * 60 * 1000;
  var RELEASES_API = "https://api.github.com/repos/Finarfin12/aksera/releases?per_page=10";
  var FALLBACK_REL_URL = "https://github.com/Finarfin12/aksera/releases/tag/v0.6.4";

  var currentLang = "en";
  var latestRelease = null;

  function detectInitialLang() {
    try {
      var saved = localStorage.getItem(LANG_KEY);
      if (saved === "id" || saved === "en") return saved;
    } catch (_) {}
    var navLang = (navigator.language || "en").toLowerCase();
    return navLang.indexOf("id") === 0 ? "id" : "en";
  }

  function applyLang(lang) {
    var dict = (window.AKSERA_I18N && window.AKSERA_I18N[lang]) || {};
    currentLang = lang;
    document.documentElement.lang = lang;
    if (dict.meta_title) document.title = dict.meta_title;
    var metaDesc = document.querySelector('meta[name="description"]');
    if (metaDesc && dict.meta_desc) metaDesc.setAttribute("content", dict.meta_desc);

    var nodes = document.querySelectorAll("[data-i18n]");
    for (var i = 0; i < nodes.length; i++) {
      var key = nodes[i].getAttribute("data-i18n");
      if (Object.prototype.hasOwnProperty.call(dict, key)) {
        nodes[i].textContent = dict[key];
      }
    }
    var langBtn = document.getElementById("lang-btn");
    if (langBtn && dict.lang_aria) {
      langBtn.setAttribute("aria-label", dict.lang_aria);
    }
    if (latestRelease) renderRelease(latestRelease);
  }

  function formatMb(bytes) {
    if (!bytes || bytes <= 0) return "";
    return (bytes / (1024 * 1024)).toFixed(1) + " MB";
  }

  function formatDate(iso) {
    if (!iso) return "";
    try {
      var d = new Date(iso);
      return d.toLocaleDateString(currentLang === "id" ? "id-ID" : "en-US", {
        year: "numeric",
        month: "short",
        day: "numeric"
      });
    } catch (_) {
      return iso.slice(0, 10);
    }
  }

  function renderRelease(rel) {
    latestRelease = rel;
    var assets = rel.assets || [];
    var setup = assets.find(function (a) { return /-setup\.exe$/i.test(a.name); });
    var zip = assets.find(function (a) { return /_x64-portable\.zip$/i.test(a.name); });
    var sums = assets.find(function (a) { return a.name === "SHA256SUMS.txt"; });
    var fallbackPage = rel.html_url || FALLBACK_REL_URL;

    var setupUrl = setup ? setup.browser_download_url : fallbackPage;
    var zipUrl = zip ? zip.browser_download_url : fallbackPage;
    var sumsUrl = sums ? sums.browser_download_url : fallbackPage;

    var heroBtn = document.getElementById("hero-dl-btn");
    var dlSetup = document.getElementById("dl-setup");
    var dlZip = document.getElementById("dl-zip");
    var dlSums = document.getElementById("dl-sums");
    var badge = document.getElementById("hero-badge");
    var meta = document.getElementById("dl-release-meta");

    if (heroBtn) heroBtn.href = setupUrl;
    if (dlSetup) dlSetup.href = setupUrl;
    if (dlZip) dlZip.href = zipUrl;
    if (dlSums) dlSums.href = sumsUrl;
    if (badge && rel.tag_name) badge.textContent = rel.tag_name;

    if (meta) {
      var parts = [];
      if (rel.tag_name) parts.push(rel.tag_name);
      var dt = formatDate(rel.published_at);
      if (dt) parts.push(dt);
      if (setup && setup.size) parts.push(formatMb(setup.size) + " setup");
      if (zip && zip.size) parts.push(formatMb(zip.size) + " zip");
      if (parts.length) meta.textContent = parts.join(" · ");
    }
  }

  function loadRelease() {
    try {
      var cachedRaw = localStorage.getItem(RELEASE_CACHE_KEY);
      if (cachedRaw) {
        var cached = JSON.parse(cachedRaw);
        if (cached && cached.ts && Date.now() - cached.ts < CACHE_TTL_MS && cached.data) {
          renderRelease(cached.data);
          return;
        }
      }
    } catch (_) {}

    if (typeof fetch !== "function") return;
    fetch(RELEASES_API, { headers: { Accept: "application/vnd.github+json" } })
      .then(function (res) {
        if (!res.ok) throw new Error("HTTP " + res.status);
        return res.json();
      })
      .then(function (list) {
        if (!Array.isArray(list)) return;
        var rel = list.find(function (r) { return !r.draft && !r.prerelease; });
        if (!rel) return;
        renderRelease(rel);
        try {
          localStorage.setItem(RELEASE_CACHE_KEY, JSON.stringify({ ts: Date.now(), data: rel }));
        } catch (_) {}
      })
      .catch(function () {});
  }

  function initAnatomy() {
    var svg = document.getElementById("anatomy-svg");
    var btns = document.querySelectorAll(".ana-btn");
    if (!svg || !btns.length) return;
    var lockedPart = null;

    function setActive(part) {
      var groups = svg.querySelectorAll(".ana-part");
      if (part) {
        svg.classList.add("has-active");
      } else {
        svg.classList.remove("has-active");
      }
      for (var i = 0; i < groups.length; i++) {
        var match = part && groups[i].getAttribute("data-part") === part;
        groups[i].classList.toggle("on", !!match);
      }
      for (var j = 0; j < btns.length; j++) {
        var pressed = lockedPart && btns[j].getAttribute("data-part") === lockedPart;
        btns[j].setAttribute("aria-pressed", pressed ? "true" : "false");
      }
    }

    for (var i = 0; i < btns.length; i++) {
      (function (btn) {
        var part = btn.getAttribute("data-part");
        btn.addEventListener("mouseenter", function () {
          if (!lockedPart) setActive(part);
        });
        btn.addEventListener("mouseleave", function () {
          setActive(lockedPart);
        });
        btn.addEventListener("focus", function () {
          if (!lockedPart) setActive(part);
        });
        btn.addEventListener("blur", function () {
          setActive(lockedPart);
        });
        btn.addEventListener("click", function () {
          lockedPart = lockedPart === part ? null : part;
          setActive(lockedPart);
        });
      })(btns[i]);
    }
  }

  function initRuler() {
    var marker = document.getElementById("em-marker");
    var secLabel = document.getElementById("em-section");
    if (!marker) return;

    function updateMarker() {
      var doc = document.documentElement;
      var max = (doc.scrollHeight - window.innerHeight) || 1;
      var pct = Math.max(0, Math.min(100, (window.scrollY / max) * 100));
      marker.style.top = pct.toFixed(1) + "%";
    }
    window.addEventListener("scroll", updateMarker, { passive: true });
    updateMarker();

    if (secLabel && typeof IntersectionObserver === "function") {
      var sections = document.querySelectorAll("[data-section]");
      var obs = new IntersectionObserver(function (entries) {
        for (var i = 0; i < entries.length; i++) {
          if (entries[i].isIntersecting) {
            secLabel.textContent = entries[i].target.getAttribute("data-section");
          }
        }
      }, { rootMargin: "-35% 0px -55% 0px" });
      for (var j = 0; j < sections.length; j++) obs.observe(sections[j]);
    }
  }

  applyLang(detectInitialLang());
  var langBtn = document.getElementById("lang-btn");
  if (langBtn) {
    langBtn.addEventListener("click", function () {
      var next = currentLang === "en" ? "id" : "en";
      try { localStorage.setItem(LANG_KEY, next); } catch (_) {}
      applyLang(next);
    });
  }

  initAnatomy();
  initRuler();
  loadRelease();
})();