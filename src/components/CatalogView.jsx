import React, { useEffect, useRef, useState } from 'react';
import {
  Award,
  Brain,
  Car,
  ChevronLeft,
  ChevronRight,
  Clock,
  Compass,
  Cpu,
  Download,
  Flame,
  Gamepad2,
  Ghost,
  Heart,
  Info,
  Layers,
  Monitor,
  Package,
  Play,
  ShieldCheck,
  SlidersHorizontal,
  Smartphone,
  Sparkles,
  Star,
  Swords,
  TrendingUp,
  Trophy,
  Users,
  Wrench,
  X,
} from 'lucide-react';
import {
  fetchCatalog,
  fetchCategories,
  fetchItemReleases,
  inferItemKind,
  resolveItemDownloadUrls,
} from '../lib/graphql.js';
import { useI18n } from '../lib/i18n.js';
import SecurityBadgeCard from './SecurityBadgeCard.jsx';
import ReportBrokenButton from './ReportBrokenButton.jsx';

const CATEGORY_TILES = [
  { id: 'all', label: 'Todos', icon: Layers, platform: null, categorySlug: null },
  { id: 'pc', label: 'PC Games', icon: Gamepad2, platform: 'WINDOWS', categorySlug: null },
  { id: 'software', label: 'PC Software', icon: Package, platform: 'WINDOWS', categorySlug: 'pc-software' },
  { id: 'retro', label: 'Retro', icon: Cpu, platform: null, categorySlug: 'retro-games' },
  { id: 'android', label: 'Android', icon: Smartphone, platform: 'ANDROID', categorySlug: null },
  { id: 'ios', label: 'iOS', icon: Monitor, platform: 'IOS', categorySlug: null },
  { id: 'action', label: 'Acción', icon: Swords, platform: null, categorySlug: 'action-pc-games' },
  { id: 'adventure', label: 'Aventura', icon: Compass, platform: null, categorySlug: 'adventure-pc-games' },
  { id: 'sports', label: 'Deportes', icon: Trophy, platform: null, categorySlug: 'sports-pc-games' },
  { id: 'indie', label: 'Indie', icon: Sparkles, platform: null, categorySlug: 'indie-pc-games' },
];

const PLATFORM_TABS = [
  { id: 'all', label: 'Todo', icon: Layers },
  { id: 'pc', label: 'PC Games', icon: Gamepad2 },
  { id: 'software', label: 'PC Apps', icon: Package },
  { id: 'android', label: 'Android', icon: Smartphone },
  { id: 'ios', label: 'iOS', icon: Monitor },
  { id: 'retro', label: 'Retro', icon: Cpu },
];

const GENRE_FILTER_PILLS = [
  { slug: '', label: 'Todos los géneros', icon: Layers },
  { slug: 'action-pc-games', label: 'Acción', icon: Swords },
  { slug: 'adventure-pc-games', label: 'Aventura', icon: Compass },
  { slug: 'rpg-pc-games', label: 'RPG', icon: Sparkles },
  { slug: 'strategy-pc-games', label: 'Estrategia', icon: Brain },
  { slug: 'sports-pc-games', label: 'Deportes', icon: Trophy },
  { slug: 'racing-pc-games', label: 'Carreras', icon: Car },
  { slug: 'simulation-pc-games', label: 'Simulación', icon: Wrench },
  { slug: 'horror-pc-games', label: 'Terror', icon: Ghost },
  { slug: 'indie-pc-games', label: 'Indie', icon: Sparkles },
  { slug: 'multiplayer-pc-games', label: 'Multijugador', icon: Users },
];

const SORT_PILLS = [
  { value: 'POPULARITY', label: 'Popular', icon: Flame },
  { value: 'NEWEST', label: 'Recientes', icon: Clock },
  { value: 'DOWNLOADS', label: 'Descargas', icon: TrendingUp },
  { value: 'RATING', label: 'Valoración', icon: Award },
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
  externalSelectedItem = null,
  onClearExternalSelected,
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
  const [sortBy, setSortBy] = useState('POPULARITY');
  const [onlyVerified, setOnlyVerified] = useState(false);
  const [favorites, setFavorites] = useState(() => new Set());
  const [categories, setCategories] = useState([]);
  const [page, setPage] = useState(1);
  const [pagination, setPagination] = useState({ totalCount: 0, totalPages: 1, hasNextPage: false });
  const [items, setItems] = useState([]);
  const [homeFeed, setHomeFeed] = useState([]);
  const [heroItems, setHeroItems] = useState([]);
  const [heroIdx, setHeroIdx] = useState(0);
  const [selectedItem, setSelectedItem] = useState(null);
  const [selectedReleases, setSelectedReleases] = useState([]);
  const [lightboxUrl, setLightboxUrl] = useState(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');
  const previousSearchQuery = useRef(searchQuery);

  useEffect(() => {
    if (externalSelectedItem) {
      setSelectedItem(externalSelectedItem);
      onClearExternalSelected?.();
    }
  }, [externalSelectedItem, onClearExternalSelected]);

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
    if (!selectedItem?.slug) {
      setSelectedReleases([]);
      return;
    }
    let active = true;
    fetchItemReleases(selectedItem.slug).then((vers) => {
      if (active) setSelectedReleases(vers);
    });
    return () => {
      active = false;
    };
  }, [selectedItem?.slug]);

  useEffect(() => {
    if (!selectedItem && !lightboxUrl) return undefined;
    const handleKeyDown = (event) => {
      if (event.key === 'Escape') {
        if (lightboxUrl) setLightboxUrl(null);
        else setSelectedItem(null);
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [selectedItem, lightboxUrl]);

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
      const urls = await resolveItemDownloadUrls(item);
      if (!urls.length) {
        onNotify?.('No hay enlace de descarga disponible para este título.', 'warning');
        return;
      }
      onInstall({ ...item, downloadUrl: urls[0], mirrorUrls: urls }, itemType, consoleSlug);
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    }
  };

  const resetFilters = () => {
    setActiveTile('all');
    setSelectedCategory('');
    setSortBy('POPULARITY');
    setOnlyVerified(false);
    setPage(1);
  };

  const hero = heroItems[heroIdx];
  const selectedInstalled = selectedItem && library.find((item) => item.id === selectedItem.id);
  const formattedReleaseDate = formatCatalogDate(selectedItem?.releaseDate, lang);
  const formattedUpdatedDate = formatCatalogDate(selectedItem?.lastUpdated, lang);
  const screenshots = (selectedItem?.images || [])
    .filter((image) => image?.url && image.url !== selectedItem.coverImage)
    .sort((a, b) => (a.order ?? 0) - (b.order ?? 0));

  // ── Full-Page Game Details View (Steam / Epic style) ──
  if (selectedItem) {
    const heroArt = selectedItem.heroImage || selectedItem.coverImage || screenshots[0]?.url;
    const { itemType, consoleSlug } = inferItemKind(selectedItem);
    return (
      <div className="detail-page">
        <div className="detail-topbar">
          <button
            type="button"
            className="btn"
            onClick={() => setSelectedItem(null)}
          >
            <ChevronLeft size={15} /> Volver {showHero ? 'al inicio' : 'a Explorar'}
          </button>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <button
              type="button"
              className="btn"
              onClick={() =>
                setFavorites((prev) => {
                  const next = new Set(prev);
                  if (next.has(selectedItem.id)) next.delete(selectedItem.id);
                  else next.add(selectedItem.id);
                  return next;
                })
              }
            >
              <Heart
                size={14}
                color={favorites.has(selectedItem.id) ? '#ec4899' : 'currentColor'}
                fill={favorites.has(selectedItem.id) ? '#ec4899' : 'none'}
              />
              {favorites.has(selectedItem.id) ? 'En favoritos' : 'Favorito'}
            </button>
          </div>
        </div>

        <section className="detail-hero-card">
          {heroArt && <img className="detail-hero-bg" src={heroArt} alt="" />}
          <div className="detail-hero-shade" />
          <div className="detail-hero-body">
            {selectedItem.coverImage ? (
              <img className="detail-cover" src={selectedItem.coverImage} alt={selectedItem.name} />
            ) : (
              <div className="detail-cover detail-cover-empty">
                <Gamepad2 size={36} />
              </div>
            )}
            <div className="detail-hero-copy">
              <div className="chip-row">
                {selectedItem.category?.name && (
                  <span className="badge" style={{ background: 'rgba(124,58,237,0.52)', color: '#fff', backdropFilter: 'blur(8px)' }}>
                    {selectedItem.category.name}
                  </span>
                )}
                {selectedItem.platform && (
                  <span className="badge" style={{ background: 'rgba(255,255,255,0.14)', color: '#fff', backdropFilter: 'blur(8px)' }}>
                    {selectedItem.platform}
                  </span>
                )}
                {selectedItem.currentVersion && (
                  <span className="badge" style={{ background: 'rgba(255,255,255,0.14)', color: '#fff', backdropFilter: 'blur(8px)' }}>
                    v{selectedItem.currentVersion}
                  </span>
                )}
              </div>

              <h1 className="detail-title">{selectedItem.name}</h1>

              {selectedItem.shortDescription && (
                <p className="detail-summary">{selectedItem.shortDescription}</p>
              )}

              <div className="detail-stats-row">
                <span className="detail-stat-pill">
                  <Star size={14} fill="#fbbf24" color="#fbbf24" />
                  {Number(selectedItem.rating || 4.8).toFixed(1)}
                </span>
                <span className="detail-stat-pill">
                  <Download size={14} />
                  {(selectedItem.downloads || 0).toLocaleString(lang)} descargas
                </span>
                {(selectedItem.currentSize || selectedItem.fileSize) && (
                  <span className="detail-stat-pill">
                    {selectedItem.currentSize || selectedItem.fileSize}
                  </span>
                )}
              </div>

              <div style={{ display: 'flex', gap: 10, marginTop: 6, flexWrap: 'wrap' }}>
                {selectedInstalled ? (
                  <button
                    className="btn btn-success"
                    style={{ padding: '11px 24px', fontSize: 13.5 }}
                    onClick={() => onLaunch(selectedInstalled)}
                  >
                    <Play size={15} /> {selectedInstalled.isInstaller ? t('runSetup') : t('play')}
                  </button>
                ) : (
                  <button
                    className="btn btn-primary"
                    style={{ padding: '11px 24px', fontSize: 13.5 }}
                    disabled={busyItemId === selectedItem.id}
                    onClick={() => handleInstallClick(selectedItem, itemType, consoleSlug)}
                  >
                    <Download size={15} /> {busyItemId === selectedItem.id ? 'Preparando descarga...' : t('downloadNow')}
                  </button>
                )}
                <ReportBrokenButton itemId={selectedItem.id} itemName={selectedItem.name} />
              </div>
            </div>
          </div>
        </section>

        <div className="detail-grid">
          <div className="detail-main">
            {screenshots.length > 0 && (
              <section className="detail-panel">
                <h2 className="detail-panel-title">{t('gameScreenshots')}</h2>
                <div className="detail-gallery">
                  {screenshots.map((image, index) => (
                    <button
                      type="button"
                      key={`${image.url}-${index}`}
                      className="detail-shot-btn"
                      onClick={() => setLightboxUrl(image.url)}
                    >
                      <img src={image.url} alt={image.alt || `${selectedItem.name} ${index + 1}`} loading="lazy" />
                    </button>
                  ))}
                </div>
              </section>
            )}

            <section className="detail-panel">
              <h2 className="detail-panel-title">{t('gameAbout')}</h2>
              <p className="detail-description">
                {selectedItem.description || selectedItem.shortDescription || t('gameNoDescription')}
              </p>
            </section>

            {selectedReleases.length > 0 && (
              <section className="detail-panel">
                <h2 className="detail-panel-title">Releases y versiones ({selectedReleases.length})</h2>
                <div className="release-list">
                  {selectedReleases.map((rel, idx) => (
                    <div className="release-item" key={`${rel.version || idx}-${idx}`}>
                      <div className="release-header">
                        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                          <span className={`badge ${rel.isActive ? 'badge-ok' : ''}`}>
                            v{rel.version || '1.0.0'}
                          </span>
                          {rel.isActive && <span className="badge badge-ok">Activa</span>}
                          {rel.size && <span className="mini-chip">{rel.size}</span>}
                        </div>
                        {rel.releaseDate && (
                          <span style={{ fontSize: 11.5, color: 'var(--muted)' }}>
                            {formatCatalogDate(rel.releaseDate, lang)}
                          </span>
                        )}
                      </div>
                      {rel.changelog && (
                        <p className="release-notes">{rel.changelog}</p>
                      )}
                    </div>
                  ))}
                </div>
              </section>
            )}

            {(selectedItem.systemRequirements?.minimum || selectedItem.systemRequirements?.recommended) && (
              <section className="detail-panel">
                <h2 className="detail-panel-title">{t('gameSystemRequirements')}</h2>
                <div className="detail-reqs-grid">
                  {selectedItem.systemRequirements.minimum && (
                    <div className="detail-req-box">
                      <div className="detail-req-label">{t('gameMinimum')}</div>
                      <p>{selectedItem.systemRequirements.minimum}</p>
                    </div>
                  )}
                  {selectedItem.systemRequirements.recommended && (
                    <div className="detail-req-box">
                      <div className="detail-req-label">{t('gameRecommended')}</div>
                      <p>{selectedItem.systemRequirements.recommended}</p>
                    </div>
                  )}
                </div>
              </section>
            )}
          </div>

          <aside className="detail-aside">
            <SecurityBadgeCard item={selectedItem} onNotify={onNotify} />
            <section className="detail-panel">
              <h2 className="detail-panel-title">{t('gameInformation')}</h2>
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
                {(selectedItem.currentSize || selectedItem.fileSize) && (
                  <div><dt>Tamaño</dt><dd>{selectedItem.currentSize || selectedItem.fileSize}</dd></div>
                )}
                {selectedItem.currentVersion && (
                  <div><dt>Versión</dt><dd>v{selectedItem.currentVersion}</dd></div>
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

              {selectedItem.genres?.length > 0 && (
                <div style={{ marginTop: 14 }}>
                  <div className="detail-req-label" style={{ marginBottom: 8 }}>{t('gameGenres')}</div>
                  <div className="game-details-tags">
                    {selectedItem.genres.map((genre) => (
                      <span className="mini-chip" key={genre}>{genre}</span>
                    ))}
                  </div>
                </div>
              )}

              {selectedItem.tags?.length > 0 && (
                <div style={{ marginTop: 14 }}>
                  <div className="detail-req-label" style={{ marginBottom: 8 }}>Etiquetas</div>
                  <div className="game-details-tags">
                    {selectedItem.tags.slice(0, 10).map((tag) => (
                      <span className="mini-chip" key={tag}>{tag}</span>
                    ))}
                  </div>
                </div>
              )}
            </section>
          </aside>
        </div>

        {lightboxUrl && (
          <div className="modal-backdrop" onClick={() => setLightboxUrl(null)}>
            <div className="detail-lightbox" onClick={(e) => e.stopPropagation()}>
              <button
                type="button"
                className="icon-circle detail-lightbox-close"
                aria-label="Cerrar imagen"
                onClick={() => setLightboxUrl(null)}
              >
                <X size={18} />
              </button>
              <img src={lightboxUrl} alt={selectedItem.name} />
            </div>
          </div>
        )}
      </div>
    );
  }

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
                    <article
                      className="game-card"
                      key={item.id}
                      style={{ cursor: 'pointer' }}
                      onClick={() => setSelectedItem(item)}
                    >
                      <div className="game-cover-wrap">
                        {item.coverImage && (
                          <img className="game-cover" src={item.coverImage} alt={item.name} loading="lazy" />
                        )}
                        <span className="game-tag-top">{item.platform || itemType.toUpperCase()}</span>
                        {item.securityVerification?.verified && (
                          <span
                            title="Verificado por VirusTotal + Sandbox"
                            style={{
                              position: 'absolute',
                              top: 8,
                              right: 8,
                              display: 'inline-flex',
                              alignItems: 'center',
                              gap: 3,
                              padding: '2px 7px',
                              borderRadius: 999,
                              fontSize: 10,
                              fontWeight: 700,
                              background: 'rgba(16, 185, 129, 0.9)',
                              color: '#fff',
                              backdropFilter: 'blur(6px)',
                            }}
                          >
                            <ShieldCheck size={11} /> VT
                          </span>
                        )}
                      </div>
                      <div className="game-card-body">
                        <h3 className="game-title" title={item.name}>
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
                            onClick={(e) => {
                              e.stopPropagation();
                              onLaunch(installed);
                            }}
                          >
                            <Play size={13} /> Jugar
                          </button>
                        ) : (
                          <button
                            className="btn btn-primary"
                            style={{ width: '100%', marginTop: 4 }}
                            disabled={busyItemId === item.id}
                            onClick={(e) => {
                              e.stopPropagation();
                              handleInstallClick(item, itemType, consoleSlug);
                            }}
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
          <div className="explore-bar-v2">
            <div className="explore-bar-top">
              <div className="explore-title-inline">
                <h1 className="title" style={{ fontSize: 20 }}>
                  {searchQuery ? `Resultados para "${searchQuery}"` : t('exploreTitle')}
                </h1>
                {pagination.totalCount > 0 && (
                  <span className="badge">{pagination.totalCount.toLocaleString(lang)} {t('titlesCount')}</span>
                )}
              </div>

              <div className="explore-controls-right">
                <div className="explore-sort-pills" role="group" aria-label="Ordenar catálogo">
                  {SORT_PILLS.map((sp) => {
                    const SIcon = sp.icon;
                    return (
                      <button
                        key={sp.value}
                        type="button"
                        className={`explore-sort-pill ${sortBy === sp.value ? 'active' : ''}`}
                        onClick={() => {
                          setSortBy(sp.value);
                          setPage(1);
                        }}
                      >
                        <SIcon size={13} />
                        <span>{sp.label}</span>
                      </button>
                    );
                  })}
                </div>

                <button
                  type="button"
                  className={`explore-verified-toggle ${onlyVerified ? 'active' : ''}`}
                  onClick={() => setOnlyVerified((v) => !v)}
                  title="Mostrar solo lanzamientos verificados con VirusTotal / ClamAV"
                >
                  <ShieldCheck size={13} />
                  <span>Verificados</span>
                </button>

                {categories.length > 0 && (
                  <div className="explore-selects">
                    <SlidersHorizontal size={13} aria-hidden="true" />
                    <select
                      className="select-pill"
                      aria-label={t('categoriesLabel')}
                      value={selectedCategory}
                      onChange={(e) => {
                        setSelectedCategory(e.target.value);
                        setPage(1);
                      }}
                    >
                      <option value="">Más categorías...</option>
                      {categories.map((cat) => (
                        <option key={cat.id} value={cat.slug}>
                          {cat.name}{cat.metadata?.totalItems ? ` (${cat.metadata.totalItems.toLocaleString(lang)})` : ''}
                        </option>
                      ))}
                    </select>
                  </div>
                )}

                {(activeTile !== 'all' || selectedCategory || sortBy !== 'POPULARITY' || onlyVerified || searchQuery) && (
                  <button
                    type="button"
                    className="btn"
                    style={{ padding: '7px 10px' }}
                    title={t('clear')}
                    onClick={() => {
                      resetFilters();
                      onClearSearch?.();
                    }}
                  >
                    <X size={13} /> {t('clear')}
                  </button>
                )}
              </div>
            </div>

            {/* Row 1: Platform Tabs */}
            <div className="explore-platform-tabs" role="tablist" aria-label="Plataformas">
              {PLATFORM_TABS.map((tab) => {
                const PIcon = tab.icon;
                const isActive = activeTile === tab.id;
                return (
                  <button
                    key={tab.id}
                    type="button"
                    role="tab"
                    aria-selected={isActive}
                    className={`explore-platform-tab ${isActive ? 'active' : ''}`}
                    onClick={() => {
                      setActiveTile(tab.id);
                      setSelectedCategory('');
                      setPage(1);
                    }}
                  >
                    <PIcon size={14} />
                    <span>{tab.label}</span>
                  </button>
                );
              })}
            </div>

            {/* Row 2: Genre / Category Icon Pills */}
            <div className="explore-pills-scroll">
              {GENRE_FILTER_PILLS.map((gp) => {
                const GIcon = gp.icon;
                const isActive = selectedCategory === gp.slug;
                return (
                  <button
                    key={gp.slug || 'all-genres'}
                    type="button"
                    className={`explore-pill-v2 ${isActive ? 'active' : ''}`}
                    onClick={() => {
                      setSelectedCategory(gp.slug);
                      setPage(1);
                    }}
                  >
                    <GIcon size={13} />
                    <span>{gp.label}</span>
                  </button>
                );
              })}
            </div>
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
      ) : error ? null : (onlyVerified ? items.filter((it) => it.securityVerification?.verified) : items).length === 0 ? (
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
            {(onlyVerified ? items.filter((it) => it.securityVerification?.verified) : items).map((item) => {
              const installed = library.find((l) => l.id === item.id);
              const { itemType, consoleSlug } = inferItemKind(item);
              const isBusy = busyItemId === item.id;

              return (
                <article
                  className="game-card"
                  key={item.id}
                  style={{ cursor: 'pointer' }}
                  onClick={() => setSelectedItem(item)}
                >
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
                        : item.platform || 'PC'}
                    </span>
                    <button
                      type="button"
                      className="game-fav-btn"
                      onClick={(e) => {
                        e.stopPropagation();
                        setFavorites((prev) => {
                          const next = new Set(prev);
                          if (next.has(item.id)) next.delete(item.id);
                          else next.add(item.id);
                          return next;
                        });
                      }}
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
                      {item.securityVerification?.verified && (
                        <span
                          className="mini-chip"
                          title="Verificado por VirusTotal + ClamAV/YARA"
                          style={{
                            color: '#34d399',
                            background: 'rgba(16,185,129,0.16)',
                            display: 'inline-flex',
                            alignItems: 'center',
                            gap: 3,
                          }}
                        >
                          <ShieldCheck size={11} /> Verificado
                        </span>
                      )}
                      {item.currentVersion && <span className="mini-chip">v{item.currentVersion}</span>}
                    </div>

                    <div className="meta-row">
                      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 3 }}>
                        <Star size={11} fill="#fbbf24" color="#fbbf24" />
                        {(item.rating || 4.8).toFixed(1)}
                      </span>
                      <span>{item.fileSize || item.currentSize || 'Nexus'}</span>
                    </div>

                    {installed ? (
                      <button
                        className="btn btn-success"
                        style={{ width: '100%', marginTop: 4 }}
                        onClick={(e) => {
                          e.stopPropagation();
                          onLaunch(installed);
                        }}
                      >
                        <Play size={13} /> {installed.isInstaller ? 'Instalar Setup' : 'Jugar'}
                      </button>
                    ) : (
                      <button
                        className="btn btn-primary"
                        style={{ width: '100%', marginTop: 4 }}
                        disabled={isBusy}
                        onClick={(e) => {
                          e.stopPropagation();
                          handleInstallClick(item, itemType, consoleSlug);
                        }}
                      >
                        <Download size={13} />
                        {isBusy ? 'Instalando...' : 'Descargar'}
                      </button>
                    )}
                  </div>
                </article>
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
    </div>
  );
}
