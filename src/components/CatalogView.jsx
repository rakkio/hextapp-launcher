import React, { useEffect, useRef, useState } from 'react';
import {
  ChevronLeft,
  ChevronRight,
  Compass,
  Cpu,
  Download,
  Gamepad2,
  Heart,
  Info,
  Monitor,
  Play,
  SlidersHorizontal,
  Smartphone,
  Sparkles,
  Star,
  Swords,
  Trophy,
  X,
} from 'lucide-react';
import {
  fetchCatalog,
  fetchCategories,
  inferItemKind,
  resolveItemDownloadUrl,
} from '../lib/graphql.js';
import { useI18n } from '../lib/i18n.js';

const CATEGORY_TILES = [
  { id: 'all', label: 'Todos', icon: Gamepad2, platform: null, categorySlug: null },
  { id: 'pc', label: 'PC Games', icon: Monitor, platform: 'WINDOWS', categorySlug: null },
  { id: 'retro', label: 'Retro', icon: Cpu, platform: null, categorySlug: 'retro-games' },
  { id: 'android', label: 'Android', icon: Smartphone, platform: 'ANDROID', categorySlug: null },
  { id: 'action', label: 'Acción', icon: Swords, platform: null, categorySlug: 'action-pc-games' },
  { id: 'adventure', label: 'Aventura', icon: Compass, platform: null, categorySlug: 'adventure-pc-games' },
  { id: 'sports', label: 'Deportes', icon: Trophy, platform: null, categorySlug: 'sports-pc-games' },
  { id: 'indie', label: 'Indie', icon: Sparkles, platform: null, categorySlug: 'indie-pc-games' },
];

function formatCatalogDate(value, locale) {
  if (!value) return null;
  const normalizedValue =
    typeof value === 'string' && /^\d+$/.test(value) ? Number(value) : value;
  const date = new Date(normalizedValue);
  return Number.isNaN(date.valueOf())
    ? null
    : new Intl.DateTimeFormat(locale, { dateStyle: 'medium' }).format(date);
}

export default function CatalogView({
  library,
  searchQuery,
  showHero = true,
  onClearSearch,
  onInstall,
  onLaunch,
  busyItemId,
  onNavigate,
  onNotify,
}) {
  const { lang, t } = useI18n();
  const [activeTile, setActiveTile] = useState('all');
  const [selectedCategory, setSelectedCategory] = useState('');
  const [showAllCats, setShowAllCats] = useState(false);
  const [sortBy, setSortBy] = useState('POPULARITY');
  const [favorites, setFavorites] = useState(() => new Set());
  const [categories, setCategories] = useState([]);
  const [page, setPage] = useState(1);
  const [pagination, setPagination] = useState({ totalCount: 0, totalPages: 1, hasNextPage: false });
  const [items, setItems] = useState([]);
  const [homeFeed, setHomeFeed] = useState([]);
  const [heroItems, setHeroItems] = useState([]);
  const [heroIdx, setHeroIdx] = useState(0);
  const [selectedItem, setSelectedItem] = useState(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');
  const previousSearchQuery = useRef(searchQuery);

  useEffect(() => {
    if (!showHero || searchQuery) return;
    fetchCatalog({ limit: 5, page: 1, platform: 'WINDOWS', sortBy: 'POPULARITY' })
      .then((res) => setHeroItems(res.items))
      .catch(() => {});
    fetchCatalog({ limit: 8, page: 1, sortBy: 'NEWEST' })
      .then((res) => setHomeFeed(res.items))
      .catch(() => {});
  }, [showHero, searchQuery]);

  useEffect(() => {
    if (showHero) return;
    fetchCategories().then(setCategories).catch(() => {});
  }, [showHero]);

  const load = async ({
    q = searchQuery,
    targetPage = page,
    tileId = activeTile,
    catSlug = selectedCategory,
    sort = sortBy,
  } = {}) => {
    setLoading(true);
    setError('');
    try {
      const tile = CATEGORY_TILES.find((t) => t.id === tileId) || CATEGORY_TILES[0];
      const res = await fetchCatalog({
        search: q,
        limit: 25,
        page: targetPage,
        platform: tile.platform,
        categorySlug: catSlug || tile.categorySlug,
        includeChildren: true,
        sortBy: sort,
      });
      setItems(res.items);
      setPagination(res.pagination);
    } catch (err) {
      setError(err.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (!selectedItem) return undefined;
    const handleKeyDown = (event) => {
      if (event.key === 'Escape') setSelectedItem(null);
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [selectedItem]);

  useEffect(() => {
    const searchChanged = previousSearchQuery.current !== searchQuery;
    previousSearchQuery.current = searchQuery;
    if (searchChanged && page !== 1) {
      setPage(1);
      return;
    }
    if (showHero && !searchQuery) return;
    load({ q: searchQuery, targetPage: page, tileId: activeTile, catSlug: selectedCategory, sort: sortBy });
  }, [page, activeTile, selectedCategory, sortBy, searchQuery, showHero]);

  const handleInstallClick = async (item, itemType, consoleSlug) => {
    try {
      const url = await resolveItemDownloadUrl(item);
      if (!url) {
        onNotify?.('No hay enlace de descarga disponible para este título.', 'warning');
        return;
      }
      onInstall({ ...item, downloadUrl: url }, itemType, consoleSlug);
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    }
  };

  const resetFilters = () => {
    setActiveTile('all');
    setSelectedCategory('');
    setSortBy('POPULARITY');
    setPage(1);
  };

  const hero = heroItems[heroIdx];
  const selectedInstalled = selectedItem && library.find((item) => item.id === selectedItem.id);
  const formattedReleaseDate = formatCatalogDate(selectedItem?.releaseDate, lang);
  const formattedUpdatedDate = formatCatalogDate(selectedItem?.lastUpdated, lang);
  const screenshots = (selectedItem?.images || [])
    .filter((image) => image?.url && image.url !== selectedItem.coverImage)
    .sort((a, b) => (a.order ?? 0) - (b.order ?? 0));

  return (
    <div>
      {showHero && hero && !searchQuery && (
        <div>
          <div className="hero-banner">
            {(hero.heroImage || hero.coverImage) && (
              <img className="hero-bg" src={hero.heroImage || hero.coverImage} alt={hero.name} />
            )}
            {heroItems.length > 1 && (
              <>
                <button
                  type="button"
                  className="hero-nav-arrow left"
                  aria-label="Anterior destacado"
                  onClick={() => setHeroIdx((i) => (i - 1 + heroItems.length) % heroItems.length)}
                >
                  <ChevronLeft size={18} />
                </button>
                <button
                  type="button"
                  className="hero-nav-arrow right"
                  aria-label="Siguiente destacado"
                  onClick={() => setHeroIdx((i) => (i + 1) % heroItems.length)}
                >
                  <ChevronRight size={18} />
                </button>
              </>
            )}
            <div className="hero-overlay">
              <div className="chip-row">
                <span className="badge" style={{ background: 'rgba(124,58,237,0.52)', color: '#fff', backdropFilter: 'blur(8px)' }}>
                  {hero.category?.name || hero.platform || 'Destacado'}
                </span>
                {hero.fileSize && (
                  <span className="badge" style={{ background: 'rgba(255,255,255,0.14)', color: '#fff', backdropFilter: 'blur(8px)' }}>
                    {hero.fileSize}
                  </span>
                )}
              </div>
              <h1 className="hero-title">{hero.name}</h1>
              <p className="hero-desc">
                {hero.shortDescription || 'Descarga directa con descompresión automática NexusCompress.'}
              </p>
              <div style={{ display: 'flex', gap: 10, marginTop: 4, flexWrap: 'wrap' }}>
                {(() => {
                  const installedHero = library.find((li) => li.id === hero.id);
                  if (installedHero) {
                    return (
                      <button className="btn btn-success" onClick={() => onLaunch(installedHero)}>
                        <Play size={14} /> Jugar ahora
                      </button>
                    );
                  }
                  return (
                    <button
                      className="btn btn-primary"
                      disabled={busyItemId === hero.id}
                      onClick={() => {
                        const { itemType, consoleSlug } = inferItemKind(hero);
                        handleInstallClick(hero, itemType, consoleSlug);
                      }}
                    >
                      <Download size={14} /> {busyItemId === hero.id ? 'Preparando...' : 'Descargar Ahora'}
                    </button>
                  );
                })()}
                <button
                  className="btn"
                  style={{ background: 'rgba(255,255,255,0.12)', color: '#fff', borderColor: 'rgba(255,255,255,0.2)', backdropFilter: 'blur(8px)' }}
                  onClick={() => setSelectedItem(hero)}
                >
                  <Info size={14} /> {t('gameDetails')}
                </button>
              </div>
            </div>
          </div>

          {heroItems.length > 1 && (
            <div className="hero-dots">
              {heroItems.map((h, i) => (
                <button
                  key={h.id}
                  className={`hero-dot ${i === heroIdx ? 'active' : ''}`}
                  aria-label={`Destacado ${i + 1}`}
                  onClick={() => setHeroIdx(i)}
                />
              ))}
            </div>
          )}

          {library.length > 0 && (
            <section className="home-section">
              <div className="section-head">
                <h2 className="section-title">
                  <span className="section-accent-bar" /> Continuar jugando
                </h2>
                <button className="btn" style={{ padding: '5px 10px', fontSize: 11.5 }} onClick={() => onNavigate?.('library')}>
                  Ver biblioteca ({library.length}) →
                </button>
              </div>
              <div className="quick-play-grid">
                {library.slice(0, 4).map((libItem) => (
                  <div className="quick-play-card" key={libItem.id}>
                    {libItem.coverUrl ? (
                      <img className="quick-play-thumb" src={libItem.coverUrl} alt={libItem.title} />
                    ) : (
                      <div className="quick-play-thumb">
                        <Gamepad2 size={20} />
                      </div>
                    )}
                    <div style={{ flex: 1, minWidth: 0 }}>
                      <div style={{ fontSize: 13, fontWeight: 700, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                        {libItem.title}
                      </div>
                      <div style={{ fontSize: 11, color: 'var(--muted)', marginTop: 2 }}>
                        {(libItem.itemType || 'pc').toUpperCase()}
                      </div>
                    </div>
                    <button
                      className="btn btn-success lib-icon-btn"
                      title={`Jugar ${libItem.title}`}
                      onClick={() => onLaunch(libItem)}
                    >
                      <Play size={14} />
                    </button>
                  </div>
                ))}
              </div>
            </section>
          )}

          <section className="home-section">
            <div className="section-head">
              <h2 className="section-title">
                <span className="section-accent-bar" /> Explorar por categoría
              </h2>
            </div>
            <div className="cat-strip">
              {CATEGORY_TILES.map((tile) => {
                const Icon = tile.icon;
                return (
                  <button
                    key={tile.id}
                    type="button"
                    className="cat-tile"
                    onClick={() => {
                      setActiveTile(tile.id);
                      setSelectedCategory('');
                      setPage(1);
                      onNavigate?.('explore');
                    }}
                  >
                    <Icon size={18} />
                    <span>{tile.label}</span>
                  </button>
                );
              })}
            </div>
          </section>

          {homeFeed.length > 0 && (
            <section className="home-section">
              <div className="section-head">
                <h2 className="section-title">
                  <span className="section-accent-bar" /> Recién llegados
                </h2>
                <button className="btn" style={{ padding: '5px 10px', fontSize: 11.5 }} onClick={() => onNavigate?.('explore')}>
                  Explorar todo →
                </button>
              </div>
              <div className="games-grid">
                {homeFeed.map((item) => {
                  const installed = library.find((li) => li.id === item.id);
                  const { itemType, consoleSlug } = inferItemKind(item);
                  return (
                    <article className="game-card" key={item.id}>
                      <div
                        className="game-cover-wrap"
                        style={{ cursor: 'pointer' }}
                        onClick={() => setSelectedItem(item)}
                      >
                        {item.coverImage && (
                          <img className="game-cover" src={item.coverImage} alt={item.name} loading="lazy" />
                        )}
                        <span className="game-tag-top">{item.platform || itemType.toUpperCase()}</span>
                      </div>
                      <div className="game-card-body">
                        <h3
                          className="game-title"
                          style={{ cursor: 'pointer' }}
                          title={item.name}
                          onClick={() => setSelectedItem(item)}
                        >
                          {item.name}
                        </h3>
                        <div className="meta-row">
                          <span>{item.fileSize || '—'}</span>
                          <span>{(item.downloads || 0).toLocaleString(lang)} ↓</span>
                        </div>
                        {installed ? (
                          <button
                            className="btn btn-success"
                            style={{ width: '100%', marginTop: 4 }}
                            onClick={() => onLaunch(installed)}
                          >
                            <Play size={13} /> Jugar
                          </button>
                        ) : (
                          <button
                            className="btn btn-primary"
                            style={{ width: '100%', marginTop: 4 }}
                            disabled={busyItemId === item.id}
                            onClick={() => handleInstallClick(item, itemType, consoleSlug)}
                          >
                            <Download size={13} /> {busyItemId === item.id ? 'Preparando...' : 'Instalar'}
                          </button>
                        )}
                      </div>
                    </article>
                  );
                })}
              </div>
            </section>
          )}
        </div>
      )}

      {showHero && !searchQuery && !hero && (
        <section className="home-discovery">
          <div className="home-discovery-icon"><Compass size={22} /></div>
          <h1>{t('homeDiscoveryTitle')}</h1>
          <p>{t('homeDiscoveryDescription')}</p>
          <button className="btn btn-primary" onClick={() => onNavigate?.('explore')}>
            {t('homeDiscoveryAction')} <ChevronRight size={14} />
          </button>
        </section>
      )}

      {(!showHero || Boolean(searchQuery)) && (
        <>
          <header className="explore-heading">
            <div className="explore-heading-copy">
              <span className="explore-eyebrow"><Compass size={14} /> {t('navExplore')}</span>
              <h1 className="explore-title">{t('exploreTitle')}</h1>
              <p className="explore-subtitle">{t('exploreSubtitle')}</p>
            </div>
            {pagination.totalCount > 0 && (
              <div className="explore-result-count">
                <strong>{pagination.totalCount.toLocaleString(lang)}</strong>
                <span>{t('titlesCount')}</span>
              </div>
            )}
          </header>

          <div className="explore-toolbar">
            <div className="explore-filter-row">
              <div className="explore-filter-group">
                <span className="explore-filter-label">{t('platformLabel')}</span>
                <div className="segmented-pills" role="group" aria-label={t('platformLabel')}>
                  {[
                    { id: 'all', label: t('all') },
                    { id: 'pc', label: 'PC' },
                    { id: 'retro', label: 'Retro' },
                    { id: 'android', label: 'Android' },
                  ].map((platform) => (
                    <button
                      key={platform.id}
                      type="button"
                      className={`seg-pill ${activeTile === platform.id && !selectedCategory ? 'active' : ''}`}
                      onClick={() => {
                        setActiveTile(platform.id);
                        setSelectedCategory('');
                        setPage(1);
                      }}
                    >
                      {platform.label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="explore-filter-actions">
                <div className="explore-filter-group explore-sort-group">
                  <label className="explore-filter-label" htmlFor="catalog-sort">{t('sortLabel')}</label>
                  <div className="explore-selects">
                    <SlidersHorizontal size={14} aria-hidden="true" />
                    <select
                      id="catalog-sort"
                      className="select-pill"
                      value={sortBy}
                      onChange={(e) => {
                        setSortBy(e.target.value);
                        setPage(1);
                      }}
                    >
                      <option value="POPULARITY">{t('sortPopular')}</option>
                      <option value="NEWEST">{t('sortNewest')}</option>
                      <option value="DOWNLOADS">{t('sortDownloads')}</option>
                      <option value="RATING">{t('sortRating')}</option>
                    </select>
                  </div>
                </div>

                {(activeTile !== 'all' || selectedCategory || sortBy !== 'POPULARITY') && (
                  <button type="button" className="btn btn-ghost explore-reset-button" onClick={resetFilters}>
                    <X size={13} /> {t('clear')}
                  </button>
                )}
              </div>
            </div>

            {categories.length > 0 && (
              <section className="explore-category-section" aria-label={t('categoriesLabel')}>
                <div className="explore-category-heading">{t('categoriesLabel')}</div>
                <div className="cat-chips-bar">
                  <button
                    type="button"
                    className={`cat-chip ${!selectedCategory ? 'active' : ''}`}
                    onClick={() => {
                      setSelectedCategory('');
                      setPage(1);
                    }}
                  >
                    {t('allFem')}
                  </button>
                  {categories.slice(0, 10).map((cat) => (
                    <button
                      key={cat.id}
                      type="button"
                      className={`cat-chip ${selectedCategory === cat.slug ? 'active' : ''}`}
                      onClick={() => {
                        setSelectedCategory(cat.slug);
                        setPage(1);
                      }}
                    >
                      <span>{cat.name}</span>
                      <span className="cat-chip-count">
                        {cat.metadata?.totalItems ? cat.metadata.totalItems.toLocaleString(lang) : ''}
                      </span>
                    </button>
                  ))}
                  {categories.length > 10 && (
                    <button
                      type="button"
                      className={`cat-chip ${showAllCats ? 'active' : ''}`}
                      aria-expanded={showAllCats}
                      aria-controls="catalog-category-drawer"
                      onClick={() => setShowAllCats((value) => !value)}
                    >
                      {showAllCats ? t('hideCats') : `+ ${t('moreCats')} (${categories.length - 10})`}
                    </button>
                  )}
                </div>

                {categories.length > 10 && (
                  <div
                    className="cat-drawer-grid"
                    id="catalog-category-drawer"
                    hidden={!showAllCats}
                  >
                    {categories.slice(10).map((cat) => (
                      <button
                        key={cat.id}
                        type="button"
                        className={`cat-drawer-item ${selectedCategory === cat.slug ? 'active' : ''}`}
                        onClick={() => {
                          setSelectedCategory(cat.slug);
                          setShowAllCats(false);
                          setPage(1);
                        }}
                      >
                        <span className="cat-drawer-name">{cat.name}</span>
                        <span className="cat-chip-count">
                          {cat.metadata?.totalItems?.toLocaleString(lang) || 0}
                        </span>
                      </button>
                    ))}
                  </div>
                )}
              </section>
            )}
          </div>

          {error && (
            <div className="explore-error" role="alert">
              <div>
                <strong>{t('catalogLoadError')}</strong>
                <span>{error}</span>
              </div>
              <button className="btn" onClick={() => load()}>
                {t('retry')}
              </button>
            </div>
          )}

      {loading ? (
        <div className="catalog-loading" role="status" aria-live="polite">
          <div className="catalog-loading-label">
            <span className="loading-spinner" aria-hidden="true" />
            <span>{t('loadingCatalog')}</span>
          </div>
          <div className="games-grid skeleton-grid" aria-hidden="true">
            {Array.from({ length: 4 }, (_, index) => (
              <div className="game-card skeleton-card" key={`catalog-skeleton-${index}`}>
                <div className="skeleton skeleton-cover" />
                <div className="game-card-body skeleton-body">
                  <span className="skeleton skeleton-title" />
                  <span className="skeleton skeleton-chip" />
                  <span className="skeleton skeleton-meta" />
                  <span className="skeleton skeleton-button" />
                </div>
              </div>
            ))}
          </div>
        </div>
      ) : error ? null : items.length === 0 ? (
        <div className="explore-empty-state">
          <div className="explore-empty-icon"><Compass size={22} /></div>
          <h2>{t('exploreEmptyTitle')}</h2>
          <p>{t('exploreEmptyDescription')}</p>
          <button
            className="btn"
            onClick={() => {
              resetFilters();
              onClearSearch?.();
            }}
          >
            <X size={14} /> {t('exploreEmptyAction')}
          </button>
        </div>
      ) : (
        <>
          <div className="games-grid">
            {items.map((item) => {
              const installed = library.find((l) => l.id === item.id);
              const { itemType, consoleSlug } = inferItemKind(item);
              const isBusy = busyItemId === item.id;

              return (
                <div className="game-card" key={item.id}>
                  <div className="game-cover-wrap">
                    {item.coverImage ? (
                      <img className="game-cover" src={item.coverImage} alt={item.name} loading="lazy" />
                    ) : (
                      <div className="game-cover" style={{ display: 'grid', placeItems: 'center' }}>
                        <Sparkles size={26} color="var(--accent)" />
                      </div>
                    )}
                    <span className="game-tag-top">
                      {itemType === 'retro'
                        ? consoleSlug?.toUpperCase()
                        : itemType === 'android'
                        ? 'APK'
                        : 'Más Popular'}
                    </span>
                    <button
                      type="button"
                      className="game-fav-btn"
                      onClick={() =>
                        setFavorites((prev) => {
                          const next = new Set(prev);
                          if (next.has(item.id)) next.delete(item.id);
                          else next.add(item.id);
                          return next;
                        })
                      }
                    >
                      <Heart
                        size={13}
                        color={favorites.has(item.id) ? '#ec4899' : '#f8fafc'}
                        fill={favorites.has(item.id) ? '#ec4899' : 'none'}
                      />
                    </button>
                  </div>

                  <div className="game-card-body">
                    <h3 className="game-title" title={item.name}>
                      {item.name}
                    </h3>

                    <div className="chip-row">
                      {item.category?.name && <span className="mini-chip">{item.category.name}</span>}
                      {item.downloadUrl?.includes('cdn.hextapp.com') && (
                        <span className="mini-chip" style={{ color: '#34d399', background: 'rgba(16,185,129,0.14)' }}>
                          Nexus CDN
                        </span>
                      )}
                      {item.currentVersion && <span className="mini-chip">v{item.currentVersion}</span>}
                    </div>

                    <div className="meta-row">
                      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 3 }}>
                        <Star size={11} fill="#fbbf24" color="#fbbf24" />
                        {(item.rating || 4.8).toFixed(1)}
                      </span>
                      <span>{item.fileSize || 'Nexus'}</span>
                    </div>

                    <button
                      className="game-details-button"
                      onClick={() => setSelectedItem(item)}
                      aria-label={`${t('gameDetails')}: ${item.name}`}
                    >
                      <Info size={13} /> {t('gameDetails')}
                    </button>

                    {installed ? (
                      <button
                        className="btn btn-success"
                        style={{ width: '100%' }}
                        onClick={() => onLaunch(installed)}
                      >
                        <Play size={13} /> {installed.isInstaller ? 'Instalar Setup' : 'Jugar'}
                      </button>
                    ) : (
                      <button
                        className="btn btn-primary"
                        style={{ width: '100%' }}
                        disabled={isBusy}
                        onClick={() => handleInstallClick(item, itemType, consoleSlug)}
                      >
                        <Download size={13} />
                        {isBusy ? 'Instalando...' : 'Descargar'}
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>

          <div
            style={{
              display: 'flex',
              justifyContent: 'center',
              alignItems: 'center',
              gap: 12,
              marginTop: 22,
            }}
          >
            <button
              className="btn"
              disabled={page <= 1}
              onClick={() => setPage((p) => Math.max(1, p - 1))}
            >
              <ChevronLeft size={14} /> Anterior
            </button>
            <span className="subtitle">
              Página {pagination.page} de {pagination.totalPages?.toLocaleString() || 1}
            </span>
            <button
              className="btn"
              disabled={!pagination.hasNextPage}
              onClick={() => setPage((p) => p + 1)}
            >
              Siguiente <ChevronRight size={14} />
            </button>
          </div>
        </>
      )}
        </>
      )}

      {selectedItem && (
        <div className="modal-backdrop game-details-backdrop" onClick={() => setSelectedItem(null)}>
          <section
            className="modal game-details-modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="game-details-title"
            onClick={(event) => event.stopPropagation()}
          >
            <header className="game-details-hero">
              {selectedItem.heroImage && (
                <img className="game-details-art" src={selectedItem.heroImage} alt="" />
              )}
              <div className="game-details-shade" />
              <button
                className="icon-circle game-details-close"
                onClick={() => setSelectedItem(null)}
                aria-label={t('gameClose')}
              >
                <X size={17} />
              </button>
              <div className="game-details-heading">
                {selectedItem.coverImage && (
                  <img className="game-details-cover" src={selectedItem.coverImage} alt="" />
                )}
                <div className="game-details-intro">
                  <div className="chip-row">
                    {selectedItem.category?.name && <span className="badge">{selectedItem.category.name}</span>}
                    {selectedItem.platform && <span className="badge">{selectedItem.platform}</span>}
                    {selectedItem.contentType && <span className="badge">{selectedItem.contentType}</span>}
                  </div>
                  <h2 className="game-details-title" id="game-details-title">{selectedItem.name}</h2>
                  {selectedItem.shortDescription && (
                    <p className="game-details-summary">{selectedItem.shortDescription}</p>
                  )}
                  <div className="game-details-highlights">
                    {selectedItem.rating > 0 && (
                      <span><Star size={14} fill="#fbbf24" color="#fbbf24" /> {Number(selectedItem.rating).toFixed(1)}</span>
                    )}
                    {selectedItem.downloads > 0 && (
                      <span><Download size={14} /> {selectedItem.downloads.toLocaleString(lang)}</span>
                    )}
                    {selectedItem.currentVersion && <span>v{selectedItem.currentVersion}</span>}
                    {selectedItem.currentSize && <span>{selectedItem.currentSize}</span>}
                  </div>
                </div>
              </div>
            </header>

            <div className="game-details-content">
              <div className="game-details-main">
                <section className="game-details-section">
                  <h3>{t('gameAbout')}</h3>
                  <p className="game-details-description">
                    {selectedItem.description || selectedItem.shortDescription || t('gameNoDescription')}
                  </p>
                </section>

                {selectedItem.genres?.length > 0 && (
                  <section className="game-details-section">
                    <h3>{t('gameGenres')}</h3>
                    <div className="game-details-tags">
                      {selectedItem.genres.map((genre) => <span className="mini-chip" key={genre}>{genre}</span>)}
                    </div>
                  </section>
                )}

                {screenshots.length > 0 && (
                  <section className="game-details-section">
                    <h3>{t('gameScreenshots')}</h3>
                    <div className="game-details-gallery">
                      {screenshots.map((image, index) => (
                        <img key={`${image.url}-${index}`} src={image.url} alt={image.alt || `${selectedItem.name} ${index + 1}`} />
                      ))}
                    </div>
                  </section>
                )}

                {(selectedItem.systemRequirements?.minimum || selectedItem.systemRequirements?.recommended) && (
                  <section className="game-details-section">
                    <h3>{t('gameSystemRequirements')}</h3>
                    {selectedItem.systemRequirements.minimum && (
                      <p><strong>{t('gameMinimum')}:</strong> {selectedItem.systemRequirements.minimum}</p>
                    )}
                    {selectedItem.systemRequirements.recommended && (
                      <p><strong>{t('gameRecommended')}:</strong> {selectedItem.systemRequirements.recommended}</p>
                    )}
                  </section>
                )}
              </div>

              <aside className="game-details-aside">
                <h3>{t('gameInformation')}</h3>
                <dl className="game-details-metadata">
                  {selectedItem.developer?.name && (
                    <div><dt>{t('gameDeveloper')}</dt><dd>{selectedItem.developer.name}</dd></div>
                  )}
                  {selectedItem.publisher && (
                    <div><dt>{t('gamePublisher')}</dt><dd>{selectedItem.publisher}</dd></div>
                  )}
                  {(selectedItem.platform || selectedItem.contentType) && (
                    <div><dt>{t('gamePlatform')}</dt><dd>{selectedItem.platform || selectedItem.contentType}</dd></div>
                  )}
                  {formattedReleaseDate && (
                    <div><dt>{t('gameReleaseDate')}</dt><dd>{formattedReleaseDate}</dd></div>
                  )}
                  {formattedUpdatedDate && (
                    <div><dt>{t('gameUpdated')}</dt><dd>{formattedUpdatedDate}</dd></div>
                  )}
                  {selectedItem.reviewsCount > 0 && (
                    <div><dt>{t('gameReviews')}</dt><dd>{selectedItem.reviewsCount.toLocaleString(lang)}</dd></div>
                  )}
                  {selectedItem.viewCount > 0 && (
                    <div><dt>{t('gameViews')}</dt><dd>{selectedItem.viewCount.toLocaleString(lang)}</dd></div>
                  )}
                  {selectedItem.retro?.region && (
                    <div><dt>{t('gameRegion')}</dt><dd>{selectedItem.retro.region}</dd></div>
                  )}
                  {selectedItem.retro?.format && (
                    <div><dt>{t('gameFormat')}</dt><dd>{selectedItem.retro.format}</dd></div>
                  )}
                </dl>
                {selectedItem.tags?.length > 0 && (
                  <div className="game-details-tags">
                    {selectedItem.tags.slice(0, 8).map((tag) => <span className="mini-chip" key={tag}>{tag}</span>)}
                  </div>
                )}
                {selectedInstalled ? (
                  <button
                    className="btn btn-success game-details-action"
                    onClick={() => {
                      onLaunch(selectedInstalled);
                      setSelectedItem(null);
                    }}
                  >
                    <Play size={14} /> {selectedInstalled.isInstaller ? t('runSetup') : t('play')}
                  </button>
                ) : (
                  <button
                    className="btn btn-primary game-details-action"
                    disabled={busyItemId === selectedItem.id}
                    onClick={() => {
                      const { itemType, consoleSlug } = inferItemKind(selectedItem);
                      handleInstallClick(selectedItem, itemType, consoleSlug);
                    }}
                  >
                    <Download size={14} /> {busyItemId === selectedItem.id ? 'Instalando...' : t('downloadNow')}
                  </button>
                )}
              </aside>
            </div>
          </section>
        </div>
      )}
    </div>
  );
}
