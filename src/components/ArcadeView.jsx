import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Download, Gamepad2, Minimize2, Play, Sparkles } from 'lucide-react';
import { fetchCatalog, inferItemKind } from '../lib/graphql.js';
import { useI18n } from '../lib/i18n.js';

const FILTERS = [
  { id: 'all', label: 'Todos' },
  { id: 'installed', label: 'Instalados' },
  { id: 'retro', label: 'Arcade & Retro' },
  { id: 'pc', label: 'PC' },
  { id: 'android', label: 'Android' },
];

export default function ArcadeView({
  library = [],
  topGames = [],
  busyId,
  onLaunch,
  onInstall,
  onExit,
}) {
  const { t } = useI18n();
  const [filter, setFilter] = useState('all');
  const [arcadeCatalog, setArcadeCatalog] = useState([]);
  const [selectedIdx, setSelectedIdx] = useState(0);
  const [padConnected, setPadConnected] = useState(false);
  const [clock, setClock] = useState(() =>
    new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  );
  const cardRefs = useRef([]);

  useEffect(() => {
    const t = setInterval(() => {
      setClock(new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }));
    }, 15000);
    return () => clearInterval(t);
  }, []);

  useEffect(() => {
    fetchCatalog({ limit: 24, page: 1, sortBy: 'DOWNLOADS' })
      .then((res) => setArcadeCatalog(res.items || []))
      .catch(() => {});
  }, []);

  const installedIds = useMemo(() => new Set(library.map((g) => g.id)), [library]);

  const items = useMemo(() => {
    const libMapped = library.map((g) => ({
      id: g.id,
      name: g.title,
      coverImage: g.coverUrl,
      kind: g.itemType, // 'pc' | 'retro' | 'android'
      consoleSlug: g.consoleSlug,
      installed: true,
      rawLibrary: g,
    }));

    const storeSource = arcadeCatalog.length ? arcadeCatalog : topGames;
    const storeMapped = storeSource
      .filter((it) => !installedIds.has(it.id))
      .map((it) => {
        const inferred = inferItemKind(it);
        return {
          id: it.id,
          name: it.name,
          coverImage: it.coverImage,
          shortDescription: it.shortDescription,
          kind: inferred.kind,
          consoleSlug: inferred.consoleSlug,
          installed: false,
          rawStore: it,
        };
      });

    const combined = [...libMapped, ...storeMapped];
    if (filter === 'installed') return combined.filter((x) => x.installed);
    if (filter === 'retro') return combined.filter((x) => x.kind === 'retro');
    if (filter === 'pc') return combined.filter((x) => x.kind === 'pc');
    if (filter === 'android') return combined.filter((x) => x.kind === 'android');
    return combined;
  }, [library, arcadeCatalog, topGames, installedIds, filter]);

  useEffect(() => {
    setSelectedIdx(0);
  }, [filter]);

  useEffect(() => {
    if (selectedIdx >= items.length && items.length > 0) {
      setSelectedIdx(items.length - 1);
    }
  }, [items.length, selectedIdx]);

  useEffect(() => {
    const el = cardRefs.current[selectedIdx];
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', inline: 'center', block: 'nearest' });
    }
  }, [selectedIdx, items.length]);

  const selected = items[selectedIdx] || null;

  const triggerSelected = () => {
    if (!selected || busyId === selected.id) return;
    if (selected.installed) {
      onLaunch(selected.rawLibrary);
    } else {
      onInstall(selected.rawStore, selected.kind, selected.consoleSlug);
    }
  };

  useEffect(() => {
    const onKeyDown = (e) => {
      if (e.key === 'ArrowRight') {
        e.preventDefault();
        setSelectedIdx((i) => (items.length ? (i + 1) % items.length : 0));
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        setSelectedIdx((i) => (items.length ? (i - 1 + items.length) % items.length : 0));
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setFilter((cur) => {
          const idx = FILTERS.findIndex((f) => f.id === cur);
          return FILTERS[(idx - 1 + FILTERS.length) % FILTERS.length].id;
        });
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        setFilter((cur) => {
          const idx = FILTERS.findIndex((f) => f.id === cur);
          return FILTERS[(idx + 1) % FILTERS.length].id;
        });
      } else if (e.key === 'Enter' || e.key === ' ') {
        if (document.activeElement?.tagName !== 'BUTTON') {
          e.preventDefault();
          triggerSelected();
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);

    let lastPad = 0;
    let raf = 0;
    const poll = (ts) => {
      const pads = navigator.getGamepads ? navigator.getGamepads() : [];
      const pad = pads && Array.from(pads).find((p) => p && p.connected);
      setPadConnected(Boolean(pad));
      if (pad && ts - lastPad > 170) {
        const axX = pad.axes?.[0] || 0;
        const b = pad.buttons || [];
        if (b[15]?.pressed || axX > 0.55) {
          setSelectedIdx((i) => (items.length ? (i + 1) % items.length : 0));
          lastPad = ts;
        } else if (b[14]?.pressed || axX < -0.55) {
          setSelectedIdx((i) => (items.length ? (i - 1 + items.length) % items.length : 0));
          lastPad = ts;
        } else if (b[4]?.pressed) {
          setFilter((cur) => {
            const idx = FILTERS.findIndex((f) => f.id === cur);
            return FILTERS[(idx - 1 + FILTERS.length) % FILTERS.length].id;
          });
          lastPad = ts;
        } else if (b[5]?.pressed) {
          setFilter((cur) => {
            const idx = FILTERS.findIndex((f) => f.id === cur);
            return FILTERS[(idx + 1) % FILTERS.length].id;
          });
          lastPad = ts;
        } else if (b[0]?.pressed) {
          triggerSelected();
          lastPad = ts;
        } else if (b[1]?.pressed) {
          onExit();
          lastPad = ts;
        }
      }
      raf = requestAnimationFrame(poll);
    };
    raf = requestAnimationFrame(poll);

    return () => {
      window.removeEventListener('keydown', onKeyDown);
      cancelAnimationFrame(raf);
    };
  }, [items.length, selected, busyId]);

  return (
    <div className="arcade-shell">
      {selected?.coverImage && (
        <div
          className="arcade-backdrop"
          style={{ backgroundImage: `url(${selected.coverImage})` }}
        />
      )}
      <div className="arcade-scrim" />

      <header className="arcade-topbar">
        <div className="arcade-brand">
          <img src="/logo.png" alt="Hextapp" style={{ width: 26, height: 26, borderRadius: 6, objectFit: 'contain' }} />
          <span>HEXTAPP ARCADE</span>
        </div>

        <div className="arcade-filters">
          {FILTERS.map((f) => (
            <button
              key={f.id}
              className={`arcade-pill ${filter === f.id ? 'active' : ''}`}
              onClick={() => setFilter(f.id)}
            >
              {f.label}
            </button>
          ))}
        </div>

        <div className="arcade-meta">
          <span className="arcade-pad-badge">
            <Gamepad2 size={14} /> {padConnected ? t('arcadePadConnected') : t('arcadePadKeyboard')}
          </span>
          <span className="arcade-clock">{clock}</span>
          <button className="arcade-pill" onClick={onExit}>
            <Minimize2 size={14} /> {t('arcadeExitEsc')}
          </button>
        </div>
      </header>

      <main className="arcade-stage">
        {selected ? (
          <div className="arcade-hero">
            <div className="arcade-hero-info">
              <div className="arcade-badges">
                <span className="badge badge-accent">
                  {(selected.consoleSlug || selected.kind || 'GAME').toUpperCase()}
                </span>
                <span className="badge">
                  {selected.installed ? t('arcadeInstalled') : t('arcadeAvailable')}
                </span>
              </div>
              <h1 className="arcade-title">{selected.name}</h1>
              <p className="arcade-desc">
                {selected.shortDescription || t('arcadeHint')}
              </p>
              <div className="arcade-cta-row">
                <button
                  className="btn btn-primary arcade-play-btn"
                  disabled={busyId === selected.id}
                  onClick={triggerSelected}
                >
                  {selected.installed ? <Play size={20} /> : <Download size={20} />}
                  {busyId === selected.id
                    ? t('arcadePreparing')
                    : selected.installed
                    ? t('arcadePlayNow')
                    : t('arcadeInstallPlay')}
                </button>
                <span className="arcade-hint">{t('arcadeHint')}</span>
              </div>
            </div>

            <div className="arcade-hero-art">
              {selected.coverImage ? (
                <img src={selected.coverImage} alt={selected.name} />
              ) : (
                <div className="arcade-art-fallback">
                  <Sparkles size={48} color="#a78bfa" />
                </div>
              )}
            </div>
          </div>
        ) : (
          <div className="arcade-empty">No hay juegos en esta categoría todavía.</div>
        )}

        <section className="arcade-carousel">
          {items.map((item, idx) => {
            const active = idx === selectedIdx;
            return (
              <button
                key={`${item.id}-${idx}`}
                ref={(el) => (cardRefs.current[idx] = el)}
                className={`arcade-card ${active ? 'active' : ''}`}
                onClick={() => {
                  if (active) triggerSelected();
                  else setSelectedIdx(idx);
                }}
              >
                <div className="arcade-card-img">
                  {item.coverImage ? (
                    <img src={item.coverImage} alt={item.name} />
                  ) : (
                    <div className="arcade-art-fallback">
                      <Gamepad2 size={28} />
                    </div>
                  )}
                  <span className="arcade-card-tag">
                    {item.installed ? 'PLAY' : 'GET'}
                  </span>
                </div>
                <div className="arcade-card-title">{item.name}</div>
              </button>
            );
          })}
        </section>
      </main>
    </div>
  );
}
