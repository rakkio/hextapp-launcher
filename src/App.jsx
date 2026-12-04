import React, { useEffect, useState } from 'react';
import {
  Bell,
  Compass,
  Download,
  Flame,
  Gamepad2,
  Home,
  Library,
  Maximize2,
  Minimize2,
  Moon,
  Rocket,
  Search,
  Settings,
  Smartphone,
  Sun,
  TrendingUp,
  User,
} from 'lucide-react';
import CatalogView from './components/CatalogView.jsx';
import LibraryView from './components/LibraryView.jsx';
import EmulatorsView from './components/EmulatorsView.jsx';
import DownloadsView from './components/DownloadsView.jsx';
import AndroidPlayerView from './components/AndroidPlayerView.jsx';
import SettingsView from './components/SettingsView.jsx';
import ArcadeView from './components/ArcadeView.jsx';
import AuthModal from './components/AuthModal.jsx';
import AdSlot from './components/AdSlot.jsx';
import { fetchCatalog, inferItemKind, resolveItemDownloadUrl } from './lib/graphql.js';
import { invokeCmd, listenEvent, onDeepLink } from './lib/tauriBridge.js';
import { LANGUAGES, useI18n } from './lib/i18n.js';

export default function App() {
  const { lang, setLang, t } = useI18n();
  const [tab, setTab] = useState('home'); // 'home' | 'explore' | 'library' | 'emulators' | 'settings'
  const [theme, setTheme] = useState(() => localStorage.getItem('hextapp-theme') || 'dark');
  const [searchInput, setSearchInput] = useState('');
  const [activeSearch, setActiveSearch] = useState('');
  const [library, setLibrary] = useState([]);
  const [emulators, setEmulators] = useState([]);
  const [topGames, setTopGames] = useState([]);
  const [settings, setSettings] = useState(null);
  const [tasks, setTasks] = useState({});
  const [itemTitles, setItemTitles] = useState({});
  const [busyId, setBusyId] = useState(null);
  const [arcadeMode, setArcadeMode] = useState(false);
  const [authUser, setAuthUser] = useState(null);
  const [authModalMode, setAuthModalMode] = useState(null); // null | 'login' | 'register'
  const [updateInfo, setUpdateInfo] = useState(null);
  const [updatingApp, setUpdatingApp] = useState(false);
  const [launchNotice, setLaunchNotice] = useState(null);
  const [earlyExitPrompt, setEarlyExitPrompt] = useState(null);

  useEffect(() => {
    document.documentElement.setAttribute('data-arcade', arcadeMode ? 'true' : 'false');
    import('@tauri-apps/api/window')
      .then(({ getCurrentWindow }) => getCurrentWindow().setFullscreen(arcadeMode))
      .catch(() => {});
  }, [arcadeMode]);

  useEffect(() => {
    const onKeyDown = (e) => {
      if (e.key === 'F11') {
        e.preventDefault();
        setArcadeMode((v) => !v);
        return;
      }
      if (e.key === 'Escape' && arcadeMode) {
        setArcadeMode(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [arcadeMode]);

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', theme);
    localStorage.setItem('hextapp-theme', theme);
  }, [theme]);

  const toggleTheme = () => setTheme((prev) => (prev === 'dark' ? 'light' : 'dark'));

  const refreshState = async () => {
    try {
      const [lib, emus, cfg] = await Promise.all([
        invokeCmd('get_library'),
        invokeCmd('get_emulators'),
        invokeCmd('get_settings'),
      ]);
      setLibrary(lib);
      setEmulators(emus);
      setSettings(cfg);
    } catch {
      // Browser preview mode without Tauri runtime
    }
  };

  useEffect(() => {
    refreshState();
    invokeCmd('auth_me')
      .then((u) => {
        if (u && u.id) setAuthUser(u);
      })
      .catch(() => {});
    invokeCmd('check_app_update')
      .then((info) => {
        if (info?.updateAvailable) setUpdateInfo(info);
      })
      .catch(() => {});
    fetchCatalog({ limit: 5, page: 1, sortBy: 'DOWNLOADS' })
      .then((res) => setTopGames(res.items))
      .catch(() => {});

    let unlisten = () => {};
    let unlistenDeep = () => {};
    let unlistenEarlyExit = () => {};

    listenEvent('task-progress', (payload) => {
      setTasks((prev) => ({
        ...prev,
        [payload.taskId]: {
          ...payload,
          title: prev[payload.taskId]?.title || itemTitles[payload.itemId] || payload.itemId,
          updatedAt: Date.now(),
        },
      }));
    }).then((fn) => {
      unlisten = fn;
    });

    listenEvent('sandbox-early-exit', (payload) => {
      setEarlyExitPrompt(payload);
    }).then((fn) => {
      unlistenEarlyExit = fn;
    });

    onDeepLink((urls) => {
      if (urls?.length) setTab('explore');
    }).then((fn) => {
      unlistenDeep = fn;
    });

    return () => {
      unlisten();
      unlistenDeep();
      unlistenEarlyExit();
    };
  }, []);

  const handleInstallItem = async (item, itemType, consoleSlug) => {
    setItemTitles((prev) => ({ ...prev, [item.id]: item.name }));
    setBusyId(item.id);
    try {
      await invokeCmd('download_and_install_item', {
        id: item.id,
        slug: item.slug,
        title: item.name,
        coverUrl: item.coverImage || null,
        downloadUrl: item.downloadUrl,
        itemType,
        consoleSlug,
      });
      await refreshState();
      setTab('library');
    } catch (err) {
      setTab('downloads');
    } finally {
      setBusyId(null);
    }
  };

  useEffect(() => {
    invokeCmd('set_android_window_visible', { visible: tab === 'android' }).catch(() => {});
  }, [tab]);

  const handleLaunchItem = async (item) => {
    try {
      if (item.itemType === 'android') {
        setTab('android');
      }
      const res = await invokeCmd('launch_game', { itemId: item.id });
      if (res && (res.warnings?.length || res.backendUsed)) {
        setLaunchNotice({
          title: item.title,
          backend: res.backendUsed,
          mode: res.mode,
          savesDir: res.savesDir,
          warnings: res.warnings || [],
        });
      }
    } catch (err) {
      alert(err?.message || String(err));
    }
  };

  const handleInstallEmulator = async (emulatorId) => {
    setBusyId(emulatorId);
    try {
      await invokeCmd('install_emulator', { emulatorId });
      await refreshState();
    } catch (err) {
      alert(err.message);
    } finally {
      setBusyId(null);
    }
  };

  const handleSearchSubmit = (e) => {
    e.preventDefault();
    setActiveSearch(searchInput);
    if (tab !== 'home' && tab !== 'explore') {
      setTab('explore');
    }
  };

  if (arcadeMode) {
    return (
      <ArcadeView
        library={library}
        topGames={topGames}
        busyId={busyId}
        onLaunch={handleLaunchItem}
        onInstall={handleInstallItem}
        onExit={() => setArcadeMode(false)}
      />
    );
  }

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand" style={{ justifyContent: 'center', padding: '8px 0 12px' }}>
          <img
            src="/logo.png"
            alt="Hextapp"
            style={{ width: '100%', maxHeight: 107, objectFit: 'contain', display: 'block' }}
          />
        </div>

        <button className={`nav-btn ${tab === 'home' ? 'active' : ''}`} onClick={() => setTab('home')}>
          <span className="nav-btn-left">
            <Home size={16} /> {t('navHome')}
          </span>
        </button>
        <button className={`nav-btn ${tab === 'explore' ? 'active' : ''}`} onClick={() => setTab('explore')}>
          <span className="nav-btn-left">
            <Compass size={16} /> {t('navExplore')}
          </span>
        </button>
        <button className={`nav-btn ${tab === 'library' ? 'active' : ''}`} onClick={() => setTab('library')}>
          <span className="nav-btn-left">
            <Library size={16} /> {t('navLibrary')}
          </span>
          <span className="nav-pill">{library.length}</span>
        </button>
        <button className={`nav-btn ${tab === 'emulators' ? 'active' : ''}`} onClick={() => setTab('emulators')}>
          <span className="nav-btn-left">
            <Gamepad2 size={16} /> {t('navEmulators')}
          </span>
          <span className="nav-pill">{emulators.filter((e) => e.installed).length}</span>
        </button>
        <button className={`nav-btn ${tab === 'android' ? 'active' : ''}`} onClick={() => setTab('android')}>
          <span className="nav-btn-left">
            <Smartphone size={16} /> {t('navContainer')}
          </span>
        </button>
        <button className={`nav-btn ${tab === 'downloads' ? 'active' : ''}`} onClick={() => setTab('downloads')}>
          <span className="nav-btn-left">
            <Download size={16} /> {t('navDownloads')}
          </span>
          <span className="nav-pill">
            {Object.values(tasks).filter((tk) => tk.stage === 'downloading' || tk.stage === 'extracting').length}
          </span>
        </button>
        <button className={`nav-btn ${tab === 'settings' ? 'active' : ''}`} onClick={() => setTab('settings')}>
          <span className="nav-btn-left">
            <Settings size={16} /> {t('navSettings')}
          </span>
        </button>

        <AdSlot placement="left-sidebar" compact />

        <div
          className="sidebar-user"
          style={{ cursor: 'pointer' }}
          onClick={() => (authUser ? null : setAuthModalMode('login'))}
        >
          <div
            style={{
              width: 30,
              height: 30,
              borderRadius: 99,
              background: 'var(--accent-grad)',
              display: 'grid',
              placeItems: 'center',
              color: '#fff',
              fontWeight: 700,
              fontSize: 12,
              overflow: 'hidden',
            }}
          >
            {authUser?.avatar ? (
              <img src={authUser.avatar} alt={authUser.name} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
            ) : (
              (authUser?.name || authUser?.username || 'H').slice(0, 1).toUpperCase()
            )}
          </div>
          <div style={{ flex: 1, minWidth: 0 }}>
            <div style={{ fontSize: 12.5, fontWeight: 700, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
              {authUser ? authUser.name || authUser.username : 'Invitado · Iniciar sesión'}
            </div>
            <div style={{ fontSize: 11, color: authUser ? '#34d399' : 'var(--muted)' }}>
              {authUser ? `● @${authUser.username || 'online'}` : '● Modo Local'}
            </div>
          </div>
        </div>
      </aside>

      <div className="main-area">
        <header className="topbar">
          <form className="topbar-search" onSubmit={handleSearchSubmit}>
            <Search size={15} />
            <input
              placeholder={t('searchPlaceholder')}
              value={searchInput}
              onChange={(e) => setSearchInput(e.target.value)}
            />
          </form>

          <div className="topbar-actions">
            {updateInfo?.updateAvailable && (
              <button
                className="btn btn-success"
                style={{ padding: '6px 11px', fontSize: 12 }}
                disabled={updatingApp}
                onClick={async () => {
                  if (!updateInfo.downloadUrl) {
                    if (updateInfo.releaseUrl) window.open(updateInfo.releaseUrl, '_blank');
                    return;
                  }
                  setUpdatingApp(true);
                  try {
                    await invokeCmd('install_app_update', { downloadUrl: updateInfo.downloadUrl });
                  } catch (err) {
                    alert(err.message);
                  } finally {
                    setUpdatingApp(false);
                  }
                }}
              >
                <Download size={13} />{' '}
                {updatingApp ? 'Actualizando...' : `Actualizar v${updateInfo.latestVersion}`}
              </button>
            )}
            <select
              className="select-pill"
              title={t('languageLabel')}
              value={lang}
              onChange={(e) => setLang(e.target.value)}
              style={{ padding: '5px 10px', fontSize: 12 }}
            >
              {LANGUAGES.map((l) => (
                <option key={l.code} value={l.code}>
                  {l.flag} {l.code.toUpperCase()}
                </option>
              ))}
            </select>
            <button
              className="btn btn-ghost"
              title="F11"
              onClick={() => setArcadeMode((v) => !v)}
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 6,
                padding: '6px 12px',
                fontSize: 12,
                border: arcadeMode ? '1px solid var(--accent)' : undefined,
              }}
            >
              {arcadeMode ? <Minimize2 size={14} /> : <Maximize2 size={14} />}
              {arcadeMode ? t('arcadeExit') : t('arcadeEnter')}
            </button>
            <button
              className="icon-circle"
              title={theme === 'dark' ? t('themeLight') : t('themeDark')}
              onClick={toggleTheme}
            >
              {theme === 'dark' ? <Sun size={16} /> : <Moon size={16} />}
            </button>
            <button className="icon-circle" title={t('navDownloads')} onClick={() => setTab('downloads')}>
              <Bell size={16} />
            </button>
            {authUser ? (
              <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                <button
                  className="btn btn-ghost"
                  style={{ padding: '5px 10px', fontSize: 12 }}
                  onClick={async () => {
                    await invokeCmd('auth_logout').catch(() => {});
                    setAuthUser(null);
                  }}
                >
                  {authUser.username || authUser.name} · Salir
                </button>
              </div>
            ) : (
              <button
                className="btn btn-primary"
                style={{ padding: '6px 12px', fontSize: 12 }}
                onClick={() => setAuthModalMode('login')}
              >
                <User size={14} /> Login / Registro
              </button>
            )}
          </div>
        </header>

        <div className="workspace-body">
          <div className="center-scroll">
            {earlyExitPrompt && (
              <div
                className="card"
                style={{
                  padding: '10px 14px',
                  marginBottom: 14,
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  gap: 12,
                  borderColor: '#f59e0b',
                }}
              >
                <div style={{ fontSize: 12 }}>
                  <strong>{earlyExitPrompt.title}</strong> se cerró al arrancar (código{' '}
                  <code>0x{(earlyExitPrompt.exitCode >>> 0).toString(16).toUpperCase()}</code>).
                  ¿Probar en modo compatible (<strong>Restringido · menor aislamiento</strong>)?
                </div>
                <div style={{ display: 'flex', gap: 8, shrink: 0 }}>
                  <button
                    className="btn btn-success"
                    style={{ padding: '4px 10px', fontSize: 11 }}
                    onClick={async () => {
                      const target = library.find((i) => i.id === earlyExitPrompt.itemId);
                      if (target) {
                        await invokeCmd('set_item_isolation_policy', {
                          itemId: target.id,
                          isolation: {
                            backend: 'restricted',
                            mode: target.isolation?.mode || 'single',
                            permissions: target.isolation?.permissions || [],
                            maxProcesses: target.isolation?.maxProcesses ?? 64,
                          },
                        });
                        await refreshState();
                        setEarlyExitPrompt(null);
                        handleLaunchItem(target);
                      }
                    }}
                  >
                    Probar modo compatible
                  </button>
                  <button
                    className="btn"
                    style={{ padding: '4px 8px', fontSize: 11 }}
                    onClick={() => setEarlyExitPrompt(null)}
                  >
                    Cerrar
                  </button>
                </div>
              </div>
            )}
            {launchNotice && (
              <div
                className="card"
                style={{
                  padding: '10px 14px',
                  marginBottom: 14,
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'flex-start',
                  gap: 12,
                  borderColor: launchNotice.warnings.length ? '#f59e0b' : 'var(--accent)',
                }}
              >
                <div style={{ fontSize: 12 }}>
                  <strong>{launchNotice.title}</strong> — ejecutado con{' '}
                  <code>{launchNotice.backend}</code> ({launchNotice.mode}). Saves:{' '}
                  <code style={{ wordBreak: 'break-all' }}>{launchNotice.savesDir}</code>
                  {launchNotice.warnings.map((w, idx) => (
                    <div key={idx} style={{ color: '#f59e0b', marginTop: 4 }}>
                      ⚠ {w}
                    </div>
                  ))}
                </div>
                <button
                  className="btn"
                  style={{ padding: '3px 8px', fontSize: 11 }}
                  onClick={() => setLaunchNotice(null)}
                >
                  Cerrar
                </button>
              </div>
            )}
            {(tab === 'home' || tab === 'explore') && (
              <CatalogView
                library={library}
                searchQuery={activeSearch}
                onSearchChange={(q) => {
                  setSearchInput(q);
                  setActiveSearch(q);
                }}
                showHero={tab === 'home'}
                busyItemId={busyId}
                onInstall={handleInstallItem}
                onLaunch={handleLaunchItem}
              />
            )}
            {tab === 'library' && (
              <LibraryView
                library={library}
                onLaunch={handleLaunchItem}
                onRefresh={refreshState}
              />
            )}
            {tab === 'emulators' && (
              <EmulatorsView
                emulators={emulators}
                busyId={busyId}
                onInstallEmulator={handleInstallEmulator}
                onRefresh={refreshState}
              />
            )}
            {tab === 'android' && <AndroidPlayerView />}
            {tab === 'downloads' && (
              <DownloadsView
                tasks={tasks}
                onClearFinished={() =>
                  setTasks((prev) => {
                    const next = {};
                    for (const [k, v] of Object.entries(prev)) {
                      if (v.stage === 'downloading' || v.stage === 'extracting') next[k] = v;
                    }
                    return next;
                  })
                }
              />
            )}
            {tab === 'settings' && (
              <SettingsView settings={settings} onSaved={refreshState} />
            )}
          </div>

          {(tab === 'home' || tab === 'explore') && (
            <aside className="right-rail">
              <div className="rail-card">
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 10 }}>
                  <span style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 700, fontSize: 13.5 }}>
                    <TrendingUp size={15} color="#a78bfa" /> Top Juegos
                  </span>
                  <button
                    className="btn"
                    style={{ padding: '4px 8px', fontSize: 11 }}
                    onClick={() => setTab('explore')}
                  >
                    Ver todos →
                  </button>
                </div>

                {topGames.map((g, idx) => (
                  <div
                    className="top-game-row"
                    key={g.id}
                    onClick={async () => {
                      const url = await resolveItemDownloadUrl(g);
                      if (url) {
                        const { itemType, consoleSlug } = inferItemKind(g);
                        handleInstallItem({ ...g, downloadUrl: url }, itemType, consoleSlug);
                      }
                    }}
                  >
                    <span className="top-rank">{idx + 1}</span>
                    {g.coverImage ? (
                      <img className="top-thumb" src={g.coverImage} alt={g.name} />
                    ) : (
                      <div className="top-thumb" />
                    )}
                    <div style={{ minWidth: 0, flex: 1 }}>
                      <div style={{ fontSize: 12.5, fontWeight: 700, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                        {g.name}
                      </div>
                      <div style={{ fontSize: 11, color: 'var(--muted)' }}>
                        {(g.downloads || 0).toLocaleString()} descargas
                      </div>
                    </div>
                    <Download size={13} color="var(--muted)" />
                  </div>
                ))}
              </div>

              <AdSlot placement="right-rail" />
            </aside>
          )}
        </div>

        {(() => {
          const active = Object.values(tasks).find(
            (t) => t.stage === 'downloading' || t.stage === 'extracting'
          );
          if (!active) return null;
          return (
            <div className="progress-banner" style={{ cursor: 'pointer' }} onClick={() => setTab('downloads')}>
              <span className="badge badge-ok">{active.stage.toUpperCase()}</span>
              <span style={{ fontSize: 12.5, minWidth: 280 }}>{active.message}</span>
              <div className="progress-track">
                <div className="progress-fill" style={{ width: `${active.progress || 0}%` }} />
              </div>
              <span className="badge">{Math.round(active.progress || 0)}%</span>
            </div>
          );
        })()}
      </div>
      {authModalMode && (
        <AuthModal
          initialMode={authModalMode}
          onClose={() => setAuthModalMode(null)}
          onSuccess={(u) => {
            setAuthUser(u);
            setAuthModalMode(null);
          }}
        />
      )}
    </div>
  );
}
