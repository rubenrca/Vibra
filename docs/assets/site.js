(function () {
  function all(selector, root) {
    return Array.prototype.slice.call((root || document).querySelectorAll(selector));
  }

  /* ---------- Release info ---------- */

  // The appcast is the single source of truth for what the current release is, so
  // the page reads it instead of carrying a version number that goes stale.
  fetch('appcast.xml', { cache: 'no-cache' })
    .then(function (response) {
      if (!response.ok) throw new Error(response.status);
      return response.text();
    })
    .then(function (text) {
      var feed = new DOMParser().parseFromString(text, 'application/xml');
      var item = feed.querySelector('item');
      var enclosure = item && item.querySelector('enclosure');
      if (!enclosure) throw new Error('no enclosure');

      // generate_appcast writes shortVersionString as a child element of the
      // item, and falls back to titling the item with the version itself.
      var sparkleNS = 'http://www.andymatuschak.org/xml-namespaces/sparkle';
      var shortVersion = item.getElementsByTagNameNS(sparkleNS, 'shortVersionString')[0];
      var title = item.querySelector('title');
      var version = (shortVersion && shortVersion.textContent.trim()) ||
        (title && title.textContent.trim().replace(/^Vibra\s*/, '')) || '';

      var url = enclosure.getAttribute('url');
      var length = parseInt(enclosure.getAttribute('length'), 10);
      var size = length ? ' · ' + (length / 1048576).toFixed(1) + ' MB' : '';

      all('[data-download]').forEach(function (link) { link.href = url; });
      if (version) all('[data-version]').forEach(function (el) { el.textContent = 'v' + version; });
      all('[data-meta]').forEach(function (el) {
        el.textContent = 'Universal · macOS 14+ · Signed & notarized' + size;
      });
    })
    .catch(function () {
      // Leave the links pointing at the releases page: still correct, just less direct.
    });

  /* ---------- Header ---------- */

  var topbar = document.querySelector('[data-topbar]');
  var scrollQueued = false;

  function onScroll() {
    scrollQueued = false;
    topbar.classList.toggle('scrolled', window.scrollY > 24);
  }
  window.addEventListener('scroll', function () {
    if (!scrollQueued) {
      scrollQueued = true;
      requestAnimationFrame(onScroll);
    }
  }, { passive: true });

  var menu = topbar.querySelector('.menu-toggle');
  function setMenu(open) {
    menu.setAttribute('aria-expanded', String(open));
  }
  menu.addEventListener('click', function () {
    setMenu(menu.getAttribute('aria-expanded') !== 'true');
  });
  document.addEventListener('click', function (event) {
    if (!menu.contains(event.target)) setMenu(false);
  });
  document.addEventListener('keydown', function (event) {
    if (event.key === 'Escape' && menu.getAttribute('aria-expanded') === 'true') {
      setMenu(false);
      menu.focus();
    }
  });
  topbar.addEventListener('focusout', function (event) {
    if (event.relatedTarget && !topbar.contains(event.relatedTarget)) setMenu(false);
  });

  var navLinks = all('.nav a');
  var sections = navLinks.map(function (link) { return document.querySelector(link.getAttribute('href')); });
  var sectionObserver = new IntersectionObserver(function (entries) {
    entries.forEach(function (entry) {
      var link = navLinks[sections.indexOf(entry.target)];
      if (entry.isIntersecting) link.setAttribute('aria-current', 'true');
      else link.removeAttribute('aria-current');
    });
  }, { rootMargin: '-45% 0px -50% 0px' });
  sections.forEach(function (section) { sectionObserver.observe(section); });

  document.documentElement.classList.add('js');
  onScroll();

  function choices(key, change) {
    var buttons = all('[data-' + key + ']');
    function select(value) {
      buttons.forEach(function (button) {
        button.setAttribute('aria-pressed', String(button.dataset[key] === value));
      });
      change(value);
    }
    buttons.forEach(function (button) {
      button.addEventListener('click', function () { select(button.dataset[key]); });
    });
    return select;
  }

  var root = document.documentElement;
  var setAppearance = choices('appearance', function (theme) {
    if (root.dataset.theme === theme) return;
    root.dataset.theme = theme;
    syncTheme();
    try { localStorage.setItem('vibra-theme', theme); } catch {}
  });
  setAppearance(root.dataset.theme || 'dark');

  // The examples are local. They never open a shell or call an agent.
  choices('cli', function (command) {
    var agent = document.querySelector('[data-cli][aria-pressed="true"]');
    var nativeChat = document.querySelector('[data-native]');
    document.querySelector('[data-command]').textContent = command;
    nativeChat.hidden = !agent.dataset.chat;
    nativeChat.querySelector('strong').textContent = agent.dataset.chat || '';
  });

  var hints = {
    chat: 'Expand the work log or open the diff from the reply.',
    terminal: 'The shell runs the test suite in the same project.',
    diff: 'This patch includes just the two files from the reply.'
  };
  var showView = choices('view', function (view) {
    all('[data-pane]').forEach(function (pane) { pane.hidden = pane.dataset.pane !== view; });
    document.querySelector('.hint').textContent = hints[view];
  });
  document.querySelector('[data-open-diff]').addEventListener('click', function () {
    showView('diff');
    document.querySelector('[data-view="diff"]').focus({ preventScroll: true });
    var product = document.getElementById('product');
    if (product.getBoundingClientRect().top < 72) product.scrollIntoView({ block: 'start' });
  });

  choices('activity', function (view) {
    document.querySelector('.sample.activity').dataset.page = view;
    all('[data-activity-pane]').forEach(function (pane) { pane.hidden = pane.dataset.activityPane !== view; });
  });

  var provider = 'Codex', model = 'Default';
  var aliases = {
    Codex: ['Default'],
    Claude: ['Default', 'Opus', 'Sonnet', 'Haiku', 'Fable'],
    Gemini: ['Default', 'Gemini Auto', 'Gemini Pro', 'Gemini Flash']
  };
  var search = document.querySelector('[data-model-search]');
  var list = document.querySelector('[data-models]');
  var setEffort = choices('effort', function (level) {
    var label = model === 'Default' ? provider : model;
    document.querySelector('[data-provider]').textContent = label + (level === 'Default' ? '' : ' · ' + level);
  });

  function chooseModel(name) {
    model = name;
    var managed = provider === 'Gemini' || model === 'Haiku';
    var extended = provider === 'Claude' && (model === 'Opus' || model === 'Fable');
    document.querySelector('[data-managed]').hidden = !managed;
    all('[data-effort]').forEach(function (button) {
      button.hidden = managed || (button.hasAttribute('data-extended') && !extended);
    });
    all('button', list).forEach(function (button) {
      button.setAttribute('aria-pressed', String(button.dataset.model === name));
    });
    setEffort('Default');
  }

  function showModels() {
    var query = search.value.trim();
    var matches = aliases[provider].filter(function (name) {
      return name.toLowerCase().includes(query.toLowerCase());
    });
    if (/^[a-z0-9][a-z0-9._:/-]*$/i.test(query) &&
        !matches.some(function (name) { return name.toLowerCase() === query.toLowerCase(); })) {
      matches.push(query);
    }
    list.replaceChildren();
    matches.forEach(function (name) {
      var button = document.createElement('button');
      button.type = 'button';
      button.dataset.model = name;
      button.textContent = aliases[provider].includes(name) ? name : 'Use “' + name + '”';
      button.setAttribute('aria-pressed', String(name === model));
      button.addEventListener('click', function () { chooseModel(name); });
      list.appendChild(button);
    });
    if (!matches.length) list.textContent = 'No models found';
  }
  search.addEventListener('input', showModels);
  search.addEventListener('keydown', function (event) {
    if (event.key === 'Enter') list.querySelector('button')?.click();
  });
  choices('agent', function (agent) {
    provider = agent;
    var mark = document.querySelector('[data-provider-icon]');
    var symbol = 'm-' + agent.toLowerCase();
    mark.setAttribute('class', 'icon ' + symbol);
    mark.querySelector('use').setAttribute('href', '#' + symbol);
    search.value = '';
    showModels();
    chooseModel('Default');
  });
  showModels();

  var access = document.querySelector('[data-access]');
  access.addEventListener('click', function () {
    var editable = access.getAttribute('aria-pressed') !== 'true';
    access.setAttribute('aria-pressed', String(editable));
    access.querySelector('use').setAttribute('href', editable ? '#i-pencil' : '#i-shield');
    access.querySelector('span').textContent = editable ? 'Allow edits' : 'Read only';
  });

  var labels = { turn: 'Codex · 1m', local: 'Changed files', branch: 'Branch changes' };
  choices('scope', function (scope) {
    var added = 0, removed = 0;
    all('.review .file').forEach(function (file) {
      if (file.querySelector('[data-total]')) return;
      if (file.dataset.extra) file.hidden = scope !== 'branch' && scope !== file.dataset.extra;
      if (file.hidden) return;
      added += Number(file.querySelector('ins').textContent);
      var deletion = file.querySelector('del');
      if (deletion) removed += Number(deletion.textContent.slice(1));
    });
    document.querySelector('[data-total]').textContent = labels[scope];
    document.querySelector('[data-added]').textContent = '+' + added;
    document.querySelector('[data-removed]').textContent = '−' + removed;
  });

  /* ---------- Changelog ---------- */

  (function () {
    var log = document.querySelector('[data-log]');
    var more = document.querySelector('[data-log-more]');
    var FIRST = 1, PAGE = 8;
    var dateFormat = new Intl.DateTimeFormat('en', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });

    function text(url) {
      return fetch(url, { cache: 'no-cache' }).then(function (response) {
        if (!response.ok) throw new Error(response.status);
        return response.text();
      });
    }

    // The deploy publishes the changelog beside the page; a local preview reads it from GitHub.
    text('changelog.md')
      .catch(function () { return text('https://raw.githubusercontent.com/rubenrca/Vibra/main/CHANGELOG.md'); })
      .then(function (markdown) {
        var releases = parse(markdown);
        if (!releases.length) throw new Error('empty changelog');
        render(releases);
      })
      .catch(function () {
        log.innerHTML = '<article class="release"><div></div><ul><li>The release notes didn’t load. ' +
          'They’re all on <a href="https://github.com/rubenrca/Vibra/releases">GitHub Releases</a>.</li></ul></article>';
      });

    function parse(markdown) {
      var releases = [], current = null;
      markdown.split('\n').forEach(function (line) {
        var head = /^##\s+(\S+)\s+—\s+(\d{4})-(\d{2})-(\d{2})/.exec(line);
        if (head) {
          current = { version: head[1], date: Date.UTC(+head[2], head[3] - 1, +head[4]), notes: [] };
          releases.push(current);
        } else if (current && /^- /.test(line)) {
          current.notes.push(line.slice(2).trim());
        } else if (current && current.notes.length && /^\s+\S/.test(line)) {
          current.notes[current.notes.length - 1] += ' ' + line.trim();
        }
      });
      return releases;
    }

    function inline(note) {
      return note
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/`([^`]+)`/g, '<code>$1</code>')
        .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
    }

    function article(release, index) {
      var iso = new Date(release.date).toISOString().slice(0, 10);
      return '<article class="release"><div><h3 class="release-version">v' + inline(release.version) +
        (index === 0 ? ' <span class="release-latest">Latest</span>' : '') + '</h3><time datetime="' + iso + '">' +
        dateFormat.format(release.date) + '</time></div><ul>' +
        release.notes.map(function (note) { return '<li>' + inline(note) + '</li>'; }).join('') + '</ul></article>';
    }

    function render(releases) {
      var shown = Math.min(FIRST, releases.length);
      log.innerHTML = releases.slice(0, shown).map(article).join('');
      more.hidden = shown >= releases.length;
      more.onclick = function () {
        var next = Math.min(shown + PAGE, releases.length);
        log.insertAdjacentHTML('beforeend', releases.slice(shown, next).map(function (release, i) {
          return article(release, shown + i);
        }).join(''));
        shown = next;
        more.hidden = shown >= releases.length;
      };
    }
  })();
})();
