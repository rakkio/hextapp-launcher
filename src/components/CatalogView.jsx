import React, { useEffect, useState } from 'react';
import {
  ChevronLeft,
  ChevronRight,
  Compass,
  Cpu,
  Download,
  Flame,
  Gamepad2,
  Heart,
  Monitor,
  Play,
  Search,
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

export default function CatalogView({
  library,
  searchQuery,
  onSearchChange,
  showHero = true,
  onInstall,
  onLaunch,
  busyItemId,
}) {
  const { t } = useI18n();
  const [localSearch, setLocalSearch] = useState(searchQuery || '');
  const [activeTile, setActiveTile] = useState('all');
  const [selectedCategory, setSelectedCategory] = useState('');
  const [showAllCats, setShowAllCats] = useState(false);
  const [sortBy, setSortBy] = useState('POPULARITY');
  const [viewMode, setViewMode] = useState('grid');
  const [favorites, setFavorites] = useState(() => new Set());
  const [categories, setCategories] = useState([]);
  const [page, setPage] = useState(1);
  const [pagination, setPagination] = useState({ totalCount: 0, totalPages: 1, hasNextPage: false });
  const [items, setItems] = useState([]);
  const [heroItems, setHeroItems] = useState([]);
  const [heroIdx, setHeroIdx] = useState(0);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');

  useEffect(() => {
    fetchCategories().then(setCategories).catch(() => {});
    fetchCatalog({ limit: 5, page: 1, platform: 'WINDOWS', sortBy: 'POPULARITY' })
      .then((res) => setHeroItems(res.items))
      .catch(() => {});
  }, []);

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
    setLocalSearch(searchQuery || '');
    setPage(1);
    load({ q: searchQuery, targetPage: 1 });
  }, [searchQuery]);

  useEffect(() => {
    const timer = setTimeout(() => {
      if (localSearch !== (searchQuery || '') && onSearchChange) {
        onSearchChange(localSearch);
      }
    }, 320);
    return () => clearTimeout(timer);
  }, [localSearch]);

  useEffect(() => {
    load({ q: searchQuery, targetPage: page, tileId: activeTile, catSlug: selectedCategory, sort: sortBy });
  }, [page, activeTile, selectedCategory, sortBy]);

  const handleInstallClick = async (item, itemType, consoleSlug) => {
    try {
      const url = await resolveItemDownloadUrl(item);
      if (!url) {
        alert('No download link available for this item.');
        return;
      }
      onInstall({ ...item, downloadUrl: url }, itemType, consoleSlug);
    } catch (err) {
      alert(err.message);
    }
  };

  const hero = heroItems[heroIdx] || items[0];

  return (
    <div>
      {showHero && hero && !searchQuery && (
        <div>
          <div className="hero-banner">
            {(hero.heroImage || hero.coverImage) && (
              <img className="hero-bg" src={hero.heroImage || hero.coverImage} alt={hero.name} />
            )}
            <div className="hero-overlay">
              <div className="chip-row">
                <span className="badge" style={{ background: 'rgba(124,58,237,0.45)', color: '#fff' }}>
                  {hero.category?.name || hero.platform || 'Destacado'}
                </span>
                {hero.fileSize && (
                  <span className="badge" style={{ background: 'rgba(255,255,255,0.14)', color: '#fff' }}>
                    {hero.fileSize}
                  </span>
                )}
              </div>
              <h1 className="hero-title">{hero.name}</h1>
              <p className="hero-desc">
                {hero.shortDescription || 'Descarga directa con descompresión automática NexusCompress.'}
              </p>
              <div style={{ display: 'flex', gap: 10, marginTop: 4 }}>
                <button
                  className="btn btn-primary"
                  onClick={() => {
                    const { itemType, consoleSlug } = inferItemKind(hero);
                    handleInstallClick(hero, itemType, consoleSlug);
                  }}
                >
                  <Download size={14} /> Descargar Ahora
                </button>
                <button
                  className="btn"
                  style={{ background: 'rgba(255,255,255,0.12)', color: '#fff', borderColor: 'rgba(255,255,255,0.2)' }}
                  onClick={() => setHeroIdx((i) => (i + 1) % Math.max(1, heroItems.length))}
                >
                  Siguiente Destacado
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
                  onClick={() => setHeroIdx(i)}
                />
              ))}
            </div>
          )}
        </div>
      )}

      <div className="section-head">
        <h2 className="section-title">
          <span className="section-accent-bar" />
          {t('exploreTitle')}
        </h2>
        <span className="subtitle">
          {pagination.totalCount > 0 ? `${pagination.totalCount.toLocaleString()} ${t('titlesCount')}` : ''}
        </span>
      </div>

      <div className="explore-toolbar">
        <div className="explore-search-wrap">
          <Search size={16} className="explore-search-icon" />
          <input
            className="explore-search-input"
            placeholder={t('exploreSearchPlaceholder')}
            value={localSearch}
            onChange={(e) => setLocalSearch(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && onSearchChange) {
                onSearchChange(localSearch);
              }
            }}
          />
          {localSearch && (
            <button
              type="button"
              className="explore-clear-btn"
              title="Limpiar búsqueda"
              onClick={() => {
                setLocalSearch('');
                onSearchChange?.('');
              }}
            >
              <X size={14} />
            </button>
          )}
        </div>

        <div className="explore-filter-row">
          <div className="segmented-pills" role="group" aria-label="Plataforma">
            {[
              { id: 'all', label: 'Todos' },
              { id: 'pc', label: 'PC' },
              { id: 'retro', label: 'Retro' },
              { id: 'android', label: 'Android' },
            ].map((p) => (
              <button
                key={p.id}
                type="button"
                className={`seg-pill ${activeTile === p.id && !selectedCategory ? 'active' : ''}`}
                onClick={() => {
                  setActiveTile(p.id);
                  setSelectedCategory('');
                  setPage(1);
                }}
              >
                {p.label}
              </button>
            ))}
          </div>

          <div className="explore-selects">
            <SlidersHorizontal size={14} style={{ color: 'var(--muted)' }} />
            <select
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

            {(activeTile !== 'all' || selectedCategory || localSearch || sortBy !== 'POPULARITY') && (
              <button
                type="button"
                className="btn btn-ghost"
                style={{ padding: '6px 10px', fontSize: 12 }}
                onClick={() => {
                  setActiveTile('all');
                  setSelectedCategory('');
                  setSortBy('POPULARITY');
                  setLocalSearch('');
                  onSearchChange?.('');
                  setPage(1);
                }}
              >
                <X size={13} /> {t('clear')}
              </button>
            )}
          </div>
        </div>

        {categories.length > 0 && (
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
                  {cat.metadata?.totalItems ? cat.metadata.totalItems.toLocaleString() : ''}
                </span>
              </button>
            ))}
            {categories.length > 10 && (
              <button
                type="button"
                className={`cat-chip ${showAllCats ? 'active' : ''}`}
                onClick={() => setShowAllCats((v) => !v)}
              >
                {showAllCats ? t('hideCats') : `+ ${t('moreCats')} (${categories.length - 10})`}
              </button>
            )}
          </div>
        )}

        {showAllCats && categories.length > 10 && (
          <div className="cat-drawer-grid">
            {categories.slice(10, 60).map((cat) => (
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
                  {cat.metadata?.totalItems?.toLocaleString() || 0}
                </span>
              </button>
            ))}
          </div>
        )}
      </div>

      {error && (
        <div className="card" style={{ padding: 14, marginBottom: 14, borderColor: 'rgba(239,68,68,0.45)' }}>
          <strong>Catalog error:</strong> {error}
        </div>
      )}

      {loading ? (
        <p className="subtitle">Cargando catálogo desde api.hextapp.com...</p>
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
    </div>
  );
}
