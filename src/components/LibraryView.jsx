import React, { useEffect, useState } from 'react';
import {
  CheckCircle2,
  Clock,
  Compass,
  Copy,
  Download,
  ExternalLink,
  FileCode2,
  Flag,
  FolderCog,
  FolderOpen,
  Gamepad2,
  Globe,
  Play,
  RefreshCw,
  Save,
  Shield,
  ShieldCheck,
  Star,
  Trash2,
  Upload,
  Wrench,
} from 'lucide-react';
import { invokeCmd, openFileDialog, saveFileDialog } from '../lib/tauriBridge.js';
import { useI18n } from '../lib/i18n.js';
import SecurityBadgeCard from './SecurityBadgeCard.jsx';
import ReportBrokenButton, { ReportBrokenModal } from './ReportBrokenButton.jsx';

function exeBasename(path) {
  if (!path) return '';
  const parts = String(path).split(/[/\\]/);
  return parts[parts.length - 1] || path;
}

const DEFAULT_ISOLATION = {
  backend: 'restricted',
  mode: 'single',
  permissions: [],
  maxProcesses: 64,
};

function formatPlaytime(seconds) {
  if (!seconds || seconds < 60) return null;
  const hrs = Math.floor(seconds / 3600);
  const mins = Math.floor((seconds % 3600) / 60);
  if (hrs > 0) return `${hrs}h ${mins}m`;
  return `${mins}m`;
}

const LAUNCH_MODES = [
  { key: 'pc', label: 'PC (Windows .exe)', itemType: 'pc', consoleSlug: null },
  { key: 'xbox360', label: 'Xbox 360 (Xenia)', itemType: 'retro', consoleSlug: 'xbox360' },
  { key: 'xbox', label: 'Xbox', itemType: 'retro', consoleSlug: 'xbox' },
  { key: 'ps2', label: 'PlayStation 2 (PCSX2)', itemType: 'retro', consoleSlug: 'ps2' },
  { key: 'ps3', label: 'PlayStation 3 (RPCS3)', itemType: 'retro', consoleSlug: 'ps3' },
  { key: 'ps1', label: 'PlayStation 1', itemType: 'retro', consoleSlug: 'ps1' },
  { key: 'psp', label: 'PSP (PPSSPP)', itemType: 'retro', consoleSlug: 'psp' },
  { key: 'switch', label: 'Nintendo Switch', itemType: 'retro', consoleSlug: 'switch' },
  { key: 'gamecube-wii', label: 'GameCube / Wii (Dolphin)', itemType: 'retro', consoleSlug: 'gamecube-wii' },
  { key: 'wii-u', label: 'Nintendo Wii U', itemType: 'retro', consoleSlug: 'wii-u' },
  { key: '3ds', label: 'Nintendo 3DS', itemType: 'retro', consoleSlug: '3ds' },
  { key: 'nds', label: 'Nintendo DS', itemType: 'retro', consoleSlug: 'nds' },
  { key: 'n64', label: 'Nintendo 64', itemType: 'retro', consoleSlug: 'n64' },
  { key: 'gba', label: 'Game Boy Advance', itemType: 'retro', consoleSlug: 'gba' },
  { key: 'snes', label: 'Super Nintendo (SNES)', itemType: 'retro', consoleSlug: 'snes' },
  { key: 'nes', label: 'Nintendo (NES)', itemType: 'retro', consoleSlug: 'nes' },
  { key: 'dreamcast', label: 'Dreamcast', itemType: 'retro', consoleSlug: 'dreamcast' },
  { key: 'mega-drive', label: 'Mega Drive / Genesis', itemType: 'retro', consoleSlug: 'mega-drive' },
  { key: 'android', label: 'Android (APK)', itemType: 'android', consoleSlug: null },
];

export default function LibraryView({ library, onLaunch, onRefresh, onNavigate, onNotify, onOpenContextMenu }) {
  const { t } = useI18n();
  const [pickingFor, setPickingFor] = useState(null);
  const [modeFor, setModeFor] = useState(null);
  const [reportFor, setReportFor] = useState(null);
  const [selectedModeKey, setSelectedModeKey] = useState('pc');
  const [savingMode, setSavingMode] = useState(false);
  const [candidates, setCandidates] = useState([]);
  const [extractingIso, setExtractingIso] = useState(false);
  const [shieldFor, setShieldFor] = useState(null);
  const [savesFor, setSavesFor] = useState(null);
  const [savesInfo, setSavesInfo] = useState(null);
  const [savesBusy, setSavesBusy] = useState(false);
  const [policyDraft, setPolicyDraft] = useState(DEFAULT_ISOLATION);
  const [firewallBusy, setFirewallBusy] = useState(false);
  const [repReport, setRepReport] = useState(null);
  const [repLoading, setRepLoading] = useState(false);
  const [redistItems, setRedistItems] = useState([]);
  const [redistBusy, setRedistBusy] = useState(false);
  const [capabilities, setCapabilities] = useState({ vmSupported: false, appcontainerSupported: true });
  const [filterType, setFilterType] = useState('all');
  const [filterQuery, setFilterQuery] = useState('');
  const [verifyFor, setVerifyFor] = useState(null);
  const [verifyBusy, setVerifyBusy] = useState(false);
  const [verifyReport, setVerifyReport] = useState(null);

  const runIntegrityCheck = async (item, rebuildBaseline = false) => {
    setVerifyFor(item);
    setVerifyBusy(true);
    setVerifyReport(null);
    try {
      const report = await invokeCmd('verify_game_integrity', {
        itemId: item.id,
        rebuildBaseline,
      });
      setVerifyReport(report);
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
      setVerifyFor(null);
    } finally {
      setVerifyBusy(false);
    }
  };

  useEffect(() => {
    invokeCmd('get_sandbox_capabilities')
      .then((caps) => caps && setCapabilities(caps))
      .catch(() => {});
  }, []);

  const launchWithMode = async (item, mode) => {
    if (item.itemType !== 'pc') {
      return onLaunch(item);
    }
    const current = item.isolation || DEFAULT_ISOLATION;
    if (mode === 'multi' && current.mode !== 'multi') {
      const ok = window.confirm(
        `¿Ejecutar "${item.title}" en modo Online?\n\nEsto permite conexiones salientes a internet (tu red local y tus archivos siguen bloqueados). Úsalo solo si confías en el origen del juego.`
      );
      if (!ok) return;
    }
    if (current.mode !== mode) {
      await invokeCmd('set_item_isolation_policy', {
        itemId: item.id,
        isolation: {
          ...DEFAULT_ISOLATION,
          ...current,
          mode,
          permissions: mode === 'single' ? [] : current.permissions || [],
        },
      });
      await onRefresh();
    }
    return onLaunch(item);
  };

  const openIsolationModal = async (item) => {
    setShieldFor(item);
    setPolicyDraft({
      ...DEFAULT_ISOLATION,
      ...(item.isolation || {}),
      permissions: item.isolation?.permissions || [],
    });
    setRepReport(null);
    setRedistItems([]);
    invokeCmd('find_game_redistributables', { itemId: item.id })
      .then((list) => Array.isArray(list) && setRedistItems(list))
      .catch(() => {});
    if (item.executablePath) {
      setRepLoading(true);
      try {
        const rep = await invokeCmd('check_item_exe_reputation', { itemId: item.id });
        setRepReport(rep);
      } catch {
        // Ignore if executable cannot be hashed
      } finally {
        setRepLoading(false);
      }
    }
  };

  const togglePermission = (perm) => {
    setPolicyDraft((prev) => {
      const has = prev.permissions.includes(perm);
      return {
        ...prev,
        permissions: has
          ? prev.permissions.filter((p) => p !== perm)
          : [...prev.permissions, perm],
      };
    });
  };

  const saveIsolationPolicy = async () => {
    const cleanPolicy = {
      ...policyDraft,
      permissions: policyDraft.mode === 'single' ? [] : policyDraft.permissions,
    };
    await invokeCmd('set_item_isolation_policy', {
      itemId: shieldFor.id,
      isolation: cleanPolicy,
    });
    setShieldFor(null);
    onRefresh();
  };

  const openSavesModal = async (item) => {
    setSavesFor(item);
    setSavesInfo(null);
    try {
      const info = await invokeCmd('get_item_saves_info', { itemId: item.id });
      setSavesInfo(info);
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    }
  };

  const handleOpenSavesFolder = async () => {
    if (!savesFor) return;
    try {
      await invokeCmd('open_item_saves_dir', { itemId: savesFor.id });
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    }
  };

  const handleImportSaves = async () => {
    if (!savesFor) return;
    const picked = await openFileDialog({ multiple: false });
    if (!picked || typeof picked !== 'string') return;
    setSavesBusy(true);
    try {
      const info = await invokeCmd('import_item_saves', {
        itemId: savesFor.id,
        sourcePath: picked,
      });
      setSavesInfo(info);
      onNotify?.(`Partida instalada en los guardados de ${savesFor.title}.`, 'success');
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    } finally {
      setSavesBusy(false);
    }
  };

  const handleExportSaves = async () => {
    if (!savesFor) return;
    const dest = await saveFileDialog({
      defaultPath: `${savesFor.slug || savesFor.id}-saves.zip`,
      filters: [{ name: 'ZIP Backup', extensions: ['zip'] }],
    });
    if (!dest) return;
    setSavesBusy(true);
    try {
      await invokeCmd('export_item_saves', {
        itemId: savesFor.id,
        destZip: dest,
      });
      onNotify?.('Copia de seguridad de partidas exportada correctamente.', 'success');
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    } finally {
      setSavesBusy(false);
    }
  };

  const applyRealFirewall = async () => {
    if (!shieldFor) return;
    setFirewallBusy(true);
    try {
      await invokeCmd('set_item_isolation_policy', {
        itemId: shieldFor.id,
        isolation: policyDraft,
      });
      const msg = await invokeCmd('apply_item_firewall_elevated', { itemId: shieldFor.id });
      onNotify?.(msg, 'success', 4500);
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error', 6000);
    } finally {
      setFirewallBusy(false);
    }
  };

  const openExePicker = async (item) => {
    try {
      const list = await invokeCmd('scan_executables', {
        installPath: item.installPath,
        title: item.title,
      });
      setCandidates(list);
      setPickingFor(item);
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    }
  };

  const chooseExe = async (cand) => {
    await invokeCmd('set_item_executable', {
      itemId: pickingFor.id,
      executablePath: cand.path,
      isInstaller: cand.isInstaller,
    });
    setPickingFor(null);
    onRefresh();
  };

  const extractIso = async () => {
    if (!pickingFor) return;
    setExtractingIso(true);
    try {
      const list = await invokeCmd('extract_isos_in_item', { itemId: pickingFor.id });
      setCandidates(list || []);
      await onRefresh();
      if (list && list.length === 1) {
        onNotify?.(`Configurado automáticamente: ${list[0].name}`, 'success', 4000);
        setPickingFor(null);
      } else if (list && list.length > 1) {
        onNotify?.(`Extraído correctamente. Selecciona el ejecutable principal.`, 'success', 4000);
      }
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    } finally {
      setExtractingIso(false);
    }
  };

  const removeItem = async (item) => {
    await invokeCmd('remove_library_item', { itemId: item.id, deleteFiles: true });
    onNotify?.(`${item.title} eliminado de tu biblioteca.`, 'info');
    onRefresh();
  };

  const toggleFavorite = async (item) => {
    try {
      const nowFav = await invokeCmd('toggle_favorite_item', { itemId: item.id });
      await onRefresh();
      onNotify?.(
        nowFav ? `★ ${item.title} añadido a Favoritos.` : `${item.title} quitado de Favoritos.`,
        'info',
        2600
      );
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    }
  };

  const installRedistributables = async (item) => {
    setRedistBusy(true);
    try {
      const msg = await invokeCmd('install_game_redistributables', { itemId: item.id });
      onNotify?.(msg, 'success', 5500);
    } catch (err) {
      onNotify?.(err?.message || String(err), 'warning', 5000);
    } finally {
      setRedistBusy(false);
    }
  };

  const openGameFolder = async (item) => {
    try {
      await invokeCmd('open_install_folder', { itemId: item.id });
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    }
  };

  const createShortcut = async (item) => {
    try {
      await invokeCmd('create_desktop_shortcut', { itemId: item.id });
      onNotify?.(`Acceso directo de "${item.title}" creado en el Escritorio.`, 'success', 4000);
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    }
  };

  const openCardContextMenu = (e, item) => {
    if (!onOpenContextMenu) return;
    const isPc = item.itemType === 'pc';
    const items = [
      {
        id: 'play',
        label: item.isInstaller ? t('runSetup') : isPc ? 'Jugar (Sandbox Offline)' : 'Jugar',
        icon: Play,
        onClick: () => launchWithMode(item, 'single'),
      },
    ];
    if (isPc && !item.isInstaller) {
      items.push({
        id: 'play-online',
        label: 'Jugar Online (Sandbox)',
        icon: Globe,
        onClick: () => launchWithMode(item, 'multi'),
      });
    }
    items.push(
      {
        id: 'fav',
        label: item.isFavorite ? 'Quitar de Favoritos' : 'Añadir a Favoritos',
        icon: Star,
        onClick: () => toggleFavorite(item),
      },
      { divider: true },
      {
        id: 'folder',
        label: 'Abrir carpeta de instalación',
        icon: FolderOpen,
        onClick: () => openGameFolder(item),
      }
    );
    if (item.executablePath && !item.isInstaller) {
      items.push({
        id: 'shortcut',
        label: 'Crear acceso directo en Escritorio',
        icon: ExternalLink,
        onClick: () => createShortcut(item),
      });
    }
    if (isPc) {
      items.push(
        {
          id: 'saves',
          label: 'Partidas guardadas (Saves)',
          icon: Save,
          onClick: () => openSavesModal(item),
        },
        {
          id: 'shield',
          label: 'Escudo Sandbox y Seguridad',
          icon: Shield,
          onClick: () => openIsolationModal(item),
        },
        {
          id: 'exe',
          label: 'Cambiar .exe / Extraer .ISO',
          icon: FolderCog,
          onClick: () => openExePicker(item),
        },
        {
          id: 'redist',
          label: 'Instalar VC++ / DirectX (_CommonRedist)',
          icon: Wrench,
          onClick: () => installRedistributables(item),
        }
      );
    }
    items.push(
      {
        id: 'verify-integrity',
        label: 'Verificar integridad de archivos',
        icon: ShieldCheck,
        onClick: () => runIntegrityCheck(item, false),
      },
      {
        id: 'copy-path',
        label: 'Copiar ruta del juego',
        icon: Copy,
        onClick: () => {
          navigator.clipboard?.writeText(item.executablePath || item.installPath || '');
          onNotify?.('Ruta copiada al portapapeles.', 'info', 2200);
        },
      },
      {
        id: 'report-broken',
        label: 'Reportar enlace o juego roto',
        icon: Flag,
        onClick: () => setReportFor(item),
      },
      { divider: true },
      {
        id: 'remove',
        label: 'Desinstalar / Eliminar',
        icon: Trash2,
        danger: true,
        onClick: () => removeItem(item),
      }
    );

    onOpenContextMenu(e, {
      header: item.title,
      sub: item.itemType === 'retro' ? `Retro · ${item.consoleSlug}` : item.itemType.toUpperCase(),
      items,
    });
  };

  const filteredLibrary = library
    .filter((item) => {
      if (filterType === 'favorites' && !item.isFavorite) return false;
      if (filterType !== 'all' && filterType !== 'favorites' && item.itemType !== filterType) return false;
      if (filterQuery.trim()) {
        const q = filterQuery.trim().toLowerCase();
        return (
          item.title?.toLowerCase().includes(q) ||
          item.executablePath?.toLowerCase().includes(q)
        );
      }
      return true;
    })
    .sort((a, b) => Number(Boolean(b.isFavorite)) - Number(Boolean(a.isFavorite)));

  return (
    <div>
      <div className="header-row">
        <div>
          <h1 className="title">{t('libraryTitle')}</h1>
          <p className="subtitle">{t('librarySub')}</p>
        </div>
        {library.length > 0 && (
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
            {['all', 'favorites', 'pc', 'retro', 'android'].map((ft) => (
              <button
                key={ft}
                className={`btn ${filterType === ft ? 'btn-primary' : ''}`}
                style={{ padding: '6px 11px', fontSize: 12 }}
                onClick={() => setFilterType(ft)}
              >
                {ft === 'all' ? 'Todos' : ft === 'favorites' ? '★ Favoritos' : ft.toUpperCase()}
              </button>
            ))}
            <input
              className="input"
              placeholder="Filtrar biblioteca..."
              value={filterQuery}
              onChange={(e) => setFilterQuery(e.target.value)}
              style={{ width: 190, padding: '6px 12px', fontSize: 12 }}
            />
          </div>
        )}
      </div>

      {library.length === 0 ? (
        <div className="dl-empty">
          <div className="dl-empty-icon">
            <Gamepad2 size={24} />
          </div>
          <strong style={{ fontSize: 15 }}>Tu biblioteca está vacía</strong>
          <p className="subtitle" style={{ maxWidth: 380, margin: 0 }}>{t('libraryEmpty')}</p>
          {onNavigate && (
            <button className="btn btn-primary" style={{ marginTop: 8 }} onClick={() => onNavigate('explore')}>
              <Compass size={14} /> Explorar catálogo
            </button>
          )}
        </div>
      ) : filteredLibrary.length === 0 ? (
        <div className="dl-empty">
          <p className="subtitle" style={{ margin: 0 }}>No hay juegos que coincidan con el filtro.</p>
          <button
            className="btn"
            style={{ marginTop: 6 }}
            onClick={() => {
              setFilterType('all');
              setFilterQuery('');
            }}
          >
            Limpiar filtros
          </button>
        </div>
      ) : (
        <div className="grid">
          {filteredLibrary.map((item) => {
            const backend = item.isolation?.backend || 'restricted';
            const mode = item.isolation?.mode || 'single';
            const sandboxLabel =
              backend === 'vm'
                ? 'VM'
                : backend === 'appcontainer'
                ? 'AppContainer'
                : mode === 'multi'
                ? 'Sandbox · Online'
                : 'Sandbox';
            const playtimeText = formatPlaytime(item.playtimeSeconds);
            return (
              <div
                className="lib-card"
                key={item.id}
                onContextMenu={(e) => openCardContextMenu(e, item)}
              >
                <div className="lib-cover-wrap">
                  {item.coverUrl ? (
                    <img className="lib-cover-img" src={item.coverUrl} alt={item.title} loading="lazy" />
                  ) : (
                    <div className="lib-cover-placeholder">
                      <Gamepad2 size={32} />
                    </div>
                  )}
                  <div className="lib-cover-badges">
                    <span
                      className="badge"
                      style={{ background: 'rgba(7, 7, 13, 0.78)', color: '#fff', backdropFilter: 'blur(8px)' }}
                    >
                      {item.itemType === 'retro'
                        ? `RETRO · ${item.consoleSlug}`
                        : item.itemType === 'android'
                        ? 'ANDROID'
                        : 'PC'}
                    </span>
                    {item.status === 'needs_exe_selection' ? (
                      <span className="badge badge-warn" style={{ backdropFilter: 'blur(8px)' }}>
                        Elegir .exe
                      </span>
                    ) : (
                      item.itemType === 'pc' && (
                        <span
                          className="badge"
                          style={{ background: 'rgba(7, 7, 13, 0.72)', color: '#c4b5fd', backdropFilter: 'blur(8px)' }}
                        >
                          <Shield size={11} /> {sandboxLabel}
                        </span>
                      )
                    )}
                  </div>
                </div>
                <div className="card-body">
                  <h3 className="card-title" title={item.title} style={{ whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                    {item.title}
                  </h3>
                  <div className="lib-exe-chip" title={item.executablePath || t('noExeSelected')}>
                    <FileCode2 size={12} style={{ flexShrink: 0 }} />
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', flex: 1 }}>
                      {item.executablePath ? exeBasename(item.executablePath) : t('noExeSelected')}
                    </span>
                    {playtimeText && (
                      <span
                        title="Tiempo total jugado"
                        style={{ display: 'inline-flex', alignItems: 'center', gap: 3, fontSize: 11, color: '#a78bfa', flexShrink: 0 }}
                      >
                        <Clock size={11} /> {playtimeText}
                      </span>
                    )}
                    <button
                      type="button"
                      title={item.isFavorite ? 'Quitar de Favoritos' : 'Añadir a Favoritos'}
                      onClick={(e) => {
                        e.stopPropagation();
                        toggleFavorite(item);
                      }}
                      style={{
                        background: 'transparent',
                        border: 0,
                        padding: 0,
                        cursor: 'pointer',
                        display: 'inline-flex',
                        color: item.isFavorite ? '#fbbf24' : 'var(--muted)',
                        flexShrink: 0,
                      }}
                    >
                      <Star size={13} fill={item.isFavorite ? '#fbbf24' : 'none'} />
                    </button>
                  </div>
                  <div className="lib-actions-row">
                    <button
                      className="btn btn-success"
                      style={{ flex: 1 }}
                      onClick={() => launchWithMode(item, 'single')}
                    >
                      <Play size={14} /> {item.isInstaller ? t('runSetup') : 'Jugar'}
                    </button>
                    {item.itemType === 'pc' && !item.isInstaller && (
                      <button
                        className="btn lib-icon-btn"
                        title="Jugar online (permite internet, mantiene archivos y LAN bloqueados)"
                        onClick={() => launchWithMode(item, 'multi')}
                      >
                        <Globe size={14} />
                      </button>
                    )}
                    {item.itemType === 'pc' && (
                      <>
                        <button
                          className="btn lib-icon-btn"
                          title="Guardados y partidas (importar / exportar)"
                          onClick={() => openSavesModal(item)}
                        >
                          <Save size={14} />
                        </button>
                        <button
                          className="btn lib-icon-btn"
                          title="Seguridad y aislamiento"
                          onClick={() => openIsolationModal(item)}
                        >
                          <Shield size={14} />
                        </button>
                        <button
                          className="btn lib-icon-btn"
                          title="Cambiar ejecutable (.exe)"
                          onClick={() => openExePicker(item)}
                        >
                          <FolderCog size={14} />
                        </button>
                      </>
                    )}
                    <button
                      className="btn lib-icon-btn"
                      title="Cambiar plataforma / cómo abrir (PC, Xbox 360, PS2, Switch...)"
                      onClick={() => {
                        const currentKey =
                          item.itemType === 'retro'
                            ? item.consoleSlug || 'xbox360'
                            : item.itemType || 'pc';
                        setSelectedModeKey(currentKey);
                        setModeFor(item);
                      }}
                    >
                      <Gamepad2 size={14} />
                    </button>
                    <ReportBrokenButton itemId={item.id} itemName={item.title} compact />
                    <button
                      className="btn btn-danger lib-icon-btn"
                      title="Desinstalar"
                      onClick={() => removeItem(item)}
                    >
                      <Trash2 size={14} />
                    </button>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {modeFor && (
        <div className="modal-backdrop" onClick={() => !savingMode && setModeFor(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()} style={{ maxWidth: 440 }}>
            <h2 className="title" style={{ fontSize: 18, marginBottom: 6 }}>
              Cómo abrir — {modeFor.title}
            </h2>
            <p className="subtitle" style={{ marginBottom: 14 }}>
              Si la base de datos lo marcó con una plataforma incorrecta, elige aquí si se abre como PC o con un emulador específico.
            </p>
            <select
              value={selectedModeKey}
              onChange={(e) => setSelectedModeKey(e.target.value)}
              disabled={savingMode}
              style={{
                width: '100%',
                padding: '10px 12px',
                borderRadius: 10,
                background: 'rgba(255,255,255,0.06)',
                color: '#fff',
                border: '1px solid rgba(255,255,255,0.14)',
                marginBottom: 16,
              }}
            >
              {LAUNCH_MODES.map((m) => (
                <option key={m.key} value={m.key} style={{ background: '#12131c', color: '#fff' }}>
                  {m.label}
                </option>
              ))}
            </select>
            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
              <button className="btn" disabled={savingMode} onClick={() => setModeFor(null)}>
                Cancelar
              </button>
              <button
                className="btn btn-primary"
                disabled={savingMode}
                onClick={async () => {
                  const chosen = LAUNCH_MODES.find((m) => m.key === selectedModeKey) || LAUNCH_MODES[0];
                  setSavingMode(true);
                  try {
                    await invokeCmd('set_item_launch_mode', {
                      itemId: modeFor.id,
                      itemType: chosen.itemType,
                      consoleSlug: chosen.consoleSlug,
                    });
                    onNotify?.(`${modeFor.title} actualizado a ${chosen.label}.`, 'success');
                    setModeFor(null);
                    onRefresh?.();
                  } catch (err) {
                    onNotify?.(`Error cambiando modo: ${err}`, 'error');
                  } finally {
                    setSavingMode(false);
                  }
                }}
              >
                {savingMode ? 'Guardando...' : 'Guardar modo'}
              </button>
            </div>
          </div>
        </div>
      )}

      {savesFor && (
        <div className="modal-backdrop" onClick={() => setSavesFor(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()} style={{ maxWidth: 520 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 4 }}>
              <Save size={18} color="#a78bfa" />
              <h2 className="title" style={{ fontSize: 18 }}>
                Guardados — {savesFor.title}
              </h2>
            </div>
            <p className="subtitle" style={{ marginBottom: 16 }}>
              Instala archivos de avance (.zip, .7z, .sav, .dat), haz copias de seguridad o abre la carpeta aislada de partidas de este juego.
            </p>

            <div className="settings-section" style={{ marginBottom: 16, padding: 14 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                <span style={{ fontSize: 12, fontWeight: 700, color: 'var(--muted)' }}>Carpeta aislada de guardados</span>
                {savesInfo && (
                  <span className="badge">
                    {savesInfo.fileCount} archivos · {(savesInfo.totalBytes / (1024 * 1024)).toFixed(2)} MB
                  </span>
                )}
              </div>
              <code style={{ fontSize: 11.5, color: 'var(--text-soft)', wordBreak: 'break-all' }}>
                {savesInfo?.savesDir || 'Cargando...'}
              </code>
            </div>

            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              <button className="btn btn-primary" disabled={savesBusy} onClick={handleImportSaves}>
                <Upload size={14} /> {savesBusy ? 'Procesando...' : 'Importar / Instalar partida (.zip o archivo)'}
              </button>
              <div style={{ display: 'flex', gap: 8 }}>
                <button className="btn" style={{ flex: 1 }} disabled={savesBusy} onClick={handleOpenSavesFolder}>
                  <FolderOpen size={14} /> Abrir carpeta
                </button>
                <button className="btn" style={{ flex: 1 }} disabled={savesBusy} onClick={handleExportSaves}>
                  <Download size={14} /> Exportar backup (.zip)
                </button>
              </div>
            </div>

            <div style={{ display: 'flex', justifyContent: 'flex-end', marginTop: 16 }}>
              <button className="btn" onClick={() => setSavesFor(null)}>
                Cerrar
              </button>
            </div>
          </div>
        </div>
      )}

      {shieldFor && (
        <div className="modal-backdrop" onClick={() => setShieldFor(null)}>
          <div className="modal lib-modal" onClick={(e) => e.stopPropagation()} style={{ maxWidth: 560 }}>
            <div className="lib-modal-header">
              <div className="lib-modal-title-wrap">
                <Shield size={18} className="lib-modal-icon" />
                <div>
                  <h3>Aislamiento y Seguridad — {shieldFor.title}</h3>
                  <p className="subtitle" style={{ margin: 0, fontSize: 12 }}>
                    Controla permisos de red, archivos y entorno de ejecución
                  </p>
                </div>
              </div>
              <button
                type="button"
                className="lib-modal-close"
                aria-label="Cerrar"
                onClick={() => setShieldFor(null)}
              >
                ×
              </button>
            </div>
            <div style={{ marginBottom: 12 }}>
              <SecurityBadgeCard item={shieldFor} onNotify={onNotify} />
            </div>
            <p className="subtitle" style={{ fontSize: 12, marginBottom: 12 }}>
              Protege tus archivos, cuentas y PC de robos y ransomware. No protege contra un exploit del sistema o de los drivers.
            </p>

            <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
              <div className="lib-modal-section">
                <div className="lib-section-label">Backend de ejecución</div>
                <div className="lib-option-grid">
                  <button
                    type="button"
                    className={`lib-option-card ${policyDraft.backend === 'restricted' ? 'is-selected' : ''}`}
                    onClick={() => setPolicyDraft((p) => ({ ...p, backend: 'restricted' }))}
                  >
                    <strong>Restringido</strong>
                    <span>Recomendado · Bloquea carpetas sensibles</span>
                  </button>
                  <button
                    type="button"
                    className={`lib-option-card ${policyDraft.backend === 'appcontainer' ? 'is-selected' : ''}`}
                    onClick={() => setPolicyDraft((p) => ({ ...p, backend: 'appcontainer' }))}
                  >
                    <strong>AppContainer</strong>
                    <span>Estricto · Contenedor aislado</span>
                  </button>
                  {capabilities.vmSupported && (
                    <button
                      type="button"
                      className={`lib-option-card ${policyDraft.backend === 'vm' ? 'is-selected' : ''}`}
                      onClick={() => setPolicyDraft((p) => ({ ...p, backend: 'vm' }))}
                    >
                      <strong>Windows Sandbox</strong>
                      <span>VM temporal completa</span>
                    </button>
                  )}
                </div>
                {policyDraft.backend === 'appcontainer' && (
                  <p className="subtitle" style={{ fontSize: 11, color: '#f59e0b', marginTop: 6 }}>
                    AppContainer · aislamiento máximo, pero bloquea LocalLow/Documentos en juegos Unity o motores que usan carpetas conocidas de Windows (puede causar errores al guardar).
                  </p>
                )}
              </div>

              <div className="lib-modal-section">
                <div className="lib-section-label">Modo de red</div>
                <div className="lib-option-grid">
                  <button
                    type="button"
                    className={`lib-option-card ${policyDraft.mode === 'single' ? 'is-selected' : ''}`}
                    onClick={() => setPolicyDraft((p) => ({ ...p, mode: 'single' }))}
                  >
                    <strong>Singleplayer (Aislado)</strong>
                    <span>Sin acceso saliente a internet</span>
                  </button>
                  <button
                    type="button"
                    className={`lib-option-card ${policyDraft.mode === 'multi' ? 'is-selected' : ''}`}
                    onClick={() => setPolicyDraft((p) => ({ ...p, mode: 'multi' }))}
                  >
                    <strong>Multiplayer (Online)</strong>
                    <span>Permite conexión online del juego</span>
                  </button>
                </div>
              </div>

              {policyDraft.mode === 'multi' && (
                <div>
                  <div style={{ fontSize: 12, fontWeight: 700, marginBottom: 6 }}>Permisos adicionales</div>
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 6, fontSize: 12 }}>
                    <label style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                      <input
                        type="checkbox"
                        checked={policyDraft.permissions.includes('p2p')}
                        onChange={() => togglePermission('p2p')}
                      />
                      <span>P2P / Ser host (abre puertos entrantes y expone tu IP)</span>
                    </label>
                    <label style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                      <input
                        type="checkbox"
                        checked={policyDraft.permissions.includes('mic')}
                        onChange={() => togglePermission('mic')}
                      />
                      <span>Micrófono</span>
                    </label>
                    <label style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                      <input
                        type="checkbox"
                        checked={policyDraft.permissions.includes('sesion')}
                        onChange={() => togglePermission('sesion')}
                      />
                      <span>Sesión persistente (guarda token de login del juego aparte)</span>
                    </label>
                  </div>
                </div>
              )}

              <div>
                <div style={{ fontSize: 12, fontWeight: 700, marginBottom: 6 }}>
                  Límite de procesos hijos (Job Object)
                </div>
                <input
                  className="input"
                  type="number"
                  min={4}
                  max={512}
                  value={policyDraft.maxProcesses ?? 64}
                  onChange={(e) =>
                    setPolicyDraft((p) => ({
                      ...p,
                      maxProcesses: Math.max(4, Number(e.target.value) || 64),
                    }))
                  }
                  style={{ width: 120 }}
                />
              </div>

              {redistItems.length > 0 && (
                <div className="card" style={{ padding: 10, fontSize: 11.5, display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap' }}>
                  <div>
                    <div style={{ fontWeight: 700, color: '#34d399' }}>
                      Redistribuibles detectados ({redistItems.length})
                    </div>
                    <div className="subtitle" style={{ fontSize: 11 }}>
                      {Array.from(new Set(redistItems.map((r) => r.kind))).join(' · ')} — instala en 1 clic si falta alguna DLL.
                    </div>
                  </div>
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={redistBusy}
                    onClick={() => installRedistributables(shieldFor)}
                  >
                    <Wrench size={13} /> {redistBusy ? 'Instalando...' : 'Instalar VC++ / DirectX'}
                  </button>
                </div>
              )}

              <div className="card" style={{ padding: 10, fontSize: 11 }}>
                <div style={{ fontWeight: 700, marginBottom: 4 }}>Reputación SHA-256</div>
                {repLoading ? (
                  <span>Calculando hash...</span>
                ) : repReport ? (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                    <code style={{ wordBreak: 'break-all' }}>{repReport.sha256}</code>
                    {repReport.requiresElevationManifest && (
                      <span style={{ color: '#f59e0b' }}>
                        Aviso: el binario declara requireAdministrator; usa Windows Sandbox (VM).
                      </span>
                    )}
                    <a
                      href={repReport.virustotalUrl}
                      target="_blank"
                      rel="noreferrer"
                      style={{ color: '#a855f7' }}
                    >
                      Consultar hash en VirusTotal (sin subir archivo) →
                    </a>
                  </div>
                ) : (
                  <span>Selecciona un ejecutable para calcular su hash.</span>
                )}
              </div>

              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, marginTop: 6, flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className="btn"
                  disabled={firewallBusy}
                  title="Solicita UAC una sola vez para crear reglas reales de Windows Firewall"
                  onClick={applyRealFirewall}
                >
                  <Shield size={13} /> {firewallBusy ? 'Aplicando Firewall...' : 'Aplicar Firewall real (Admin)'}
                </button>
                <div style={{ display: 'flex', gap: 8 }}>
                  <button className="btn" onClick={() => setShieldFor(null)}>
                    Cancelar
                  </button>
                  <button className="btn btn-success" onClick={saveIsolationPolicy}>
                    Guardar política
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      )}

      {verifyFor && (
        <div className="modal-backdrop" onClick={() => !verifyBusy && setVerifyFor(null)}>
          <div className="modal" style={{ maxWidth: 540 }} onClick={(e) => e.stopPropagation()}>
            <h3 style={{ marginTop: 0, display: 'flex', alignItems: 'center', gap: 8 }}>
              <ShieldCheck size={18} color="#34d399" /> Verificación de integridad — {verifyFor.title}
            </h3>

            {verifyBusy ? (
              <div style={{ padding: '24px 0', textAlign: 'center', color: 'var(--muted)' }}>
                <RefreshCw size={22} style={{ marginBottom: 8 }} />
                <div style={{ fontSize: 13.5, fontWeight: 600, color: 'var(--text)' }}>
                  Analizando cabecera binaria y huellas SHA-256...
                </div>
                <div style={{ fontSize: 12, marginTop: 4 }}>
                  Comprobando archivos faltantes, truncados o corruptos en disco.
                </div>
              </div>
            ) : verifyReport ? (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                <div
                  style={{
                    padding: '12px 14px',
                    borderRadius: 12,
                    border:
                      verifyReport.status === 'corrupted'
                        ? '1px solid rgba(239,68,68,0.45)'
                        : verifyReport.status === 'warning'
                        ? '1px solid rgba(245,158,11,0.45)'
                        : '1px solid rgba(16,185,129,0.45)',
                    background:
                      verifyReport.status === 'corrupted'
                        ? 'rgba(239,68,68,0.1)'
                        : verifyReport.status === 'warning'
                        ? 'rgba(245,158,11,0.1)'
                        : 'rgba(16,185,129,0.1)',
                    fontSize: 13,
                  }}
                >
                  <div style={{ fontWeight: 700, marginBottom: 4, display: 'flex', alignItems: 'center', gap: 6 }}>
                    <CheckCircle2 size={15} />
                    {verifyReport.status === 'ok'
                      ? 'Integridad verificada (100% sano)'
                      : verifyReport.status === 'baseline_created'
                      ? 'Huella SHA-256 registrada'
                      : verifyReport.status === 'warning'
                      ? 'Verificado con advertencias'
                      : 'Corrupción o archivos faltantes detectados'}
                  </div>
                  <div style={{ color: 'var(--muted)' }}>{verifyReport.summary}</div>
                </div>

                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 8, fontSize: 12 }}>
                  <div className="card" style={{ padding: 10 }}>
                    <div style={{ color: 'var(--muted)' }}>Archivos OK</div>
                    <strong>
                      {verifyReport.okFiles} / {verifyReport.totalFilesChecked}
                    </strong>
                  </div>
                  <div className="card" style={{ padding: 10 }}>
                    <div style={{ color: 'var(--muted)' }}>Tamaño total</div>
                    <strong>{(verifyReport.totalBytes / (1024 * 1024)).toFixed(1)} MB</strong>
                  </div>
                  <div className="card" style={{ padding: 10 }}>
                    <div style={{ color: 'var(--muted)' }}>Tiempo</div>
                    <strong>{(verifyReport.elapsedMs / 1000).toFixed(2)}s</strong>
                  </div>
                </div>

                {verifyReport.exeSha256 && (
                  <div style={{ fontSize: 11, color: 'var(--muted)', wordBreak: 'break-all' }}>
                    <strong>SHA-256 ejecutable:</strong> <code>{verifyReport.exeSha256}</code>
                  </div>
                )}

                {verifyReport.missingFiles?.length > 0 && (
                  <div style={{ fontSize: 12, color: '#f87171' }}>
                    <strong>Faltantes ({verifyReport.missingFiles.length}):</strong>
                    <ul style={{ margin: '4px 0 0 16px', maxHeight: 110, overflowY: 'auto' }}>
                      {verifyReport.missingFiles.slice(0, 20).map((f) => (
                        <li key={f}>{f}</li>
                      ))}
                    </ul>
                  </div>
                )}

                {verifyReport.corruptedFiles?.length > 0 && (
                  <div style={{ fontSize: 12, color: '#f87171' }}>
                    <strong>Corruptos / modificados ({verifyReport.corruptedFiles.length}):</strong>
                    <ul style={{ margin: '4px 0 0 16px', maxHeight: 110, overflowY: 'auto' }}>
                      {verifyReport.corruptedFiles.slice(0, 20).map((f) => (
                        <li key={f}>{f}</li>
                      ))}
                    </ul>
                  </div>
                )}

                {verifyReport.warnings?.length > 0 && (
                  <div style={{ fontSize: 12, color: '#fbbf24' }}>
                    <strong>Advertencias:</strong>
                    <ul style={{ margin: '4px 0 0 16px' }}>
                      {verifyReport.warnings.map((w, i) => (
                        <li key={i}>{w}</li>
                      ))}
                    </ul>
                  </div>
                )}
              </div>
            ) : null}

            <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8, marginTop: 18 }}>
              <button
                className="btn"
                disabled={verifyBusy}
                onClick={() => runIntegrityCheck(verifyFor, true)}
                title="Actualiza la huella SHA-256 guardada si aplicaste un mod o parche intencionalmente"
              >
                <RefreshCw size={14} /> Recalcular huella
              </button>
              <button className="btn btn-primary" disabled={verifyBusy} onClick={() => setVerifyFor(null)}>
                Cerrar
              </button>
            </div>
          </div>
        </div>
      )}

      {pickingFor && (
        <div className="modal-backdrop" onClick={() => setPickingFor(null)}>
          <div className="modal lib-modal" onClick={(e) => e.stopPropagation()} style={{ maxWidth: 560 }}>
            <div className="lib-modal-header">
              <div className="lib-modal-title-wrap">
                <FolderCog size={18} className="lib-modal-icon" />
                <div>
                  <h3>Configurar Ejecutable — {pickingFor.title}</h3>
                  <p className="subtitle" style={{ margin: 0, fontSize: 12 }}>
                    Elige el binario principal, instalador o extrae/detecta la imagen .ISO
                  </p>
                </div>
              </div>
              <button
                type="button"
                className="lib-modal-close"
                aria-label="Cerrar"
                onClick={() => setPickingFor(null)}
              >
                ×
              </button>
            </div>

            <div className="lib-path-pill" title={pickingFor.installPath}>
              <FolderOpen size={13} />
              <span>{pickingFor.installPath}</span>
            </div>

            <div style={{ display: 'flex', flexDirection: 'column', gap: 8, maxHeight: 320, overflowY: 'auto' }}>
              {candidates.length === 0 ? (
                <div className="lib-empty-exe-box">
                  <p style={{ margin: 0, fontSize: 13, fontWeight: 600 }}>
                    No se encontraron ejecutables (.exe) en esta carpeta
                  </p>
                  <p className="subtitle" style={{ margin: 0, fontSize: 12 }}>
                    Si el juego viene en formato .ISO (Windows setup, portable o Xbox 360), el launcher lo extraerá o enlazará automáticamente al emulador correspondiente.
                  </p>
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={extractingIso}
                    onClick={extractIso}
                  >
                    <Wrench size={14} />
                    {extractingIso ? 'Analizando y extrayendo .ISO...' : 'Detectar / Extraer .ISO automáticamente'}
                  </button>
                </div>
              ) : (
                candidates.map((c) => (
                  <button
                    type="button"
                    key={c.path}
                    className="lib-exe-row"
                    onClick={() => chooseExe(c)}
                  >
                    <div className="lib-exe-info">
                      <strong>{c.name}</strong>
                      <span>{c.path}</span>
                    </div>
                    <span className={`badge ${c.isInstaller ? 'badge-warn' : 'badge-ok'}`}>
                      {c.isInstaller ? 'Instalador' : 'Juego'}
                    </span>
                  </button>
                ))
              )}
            </div>
          </div>
        </div>
      )}
      {reportFor && (
        <ReportBrokenModal
          itemId={reportFor.id}
          itemName={reportFor.title}
          onClose={() => setReportFor(null)}
          onReported={() => onNotify?.('Reporte enviado correctamente.', 'success', 3000)}
        />
      )}
    </div>
  );
}
