import React, { useEffect, useState } from 'react';
import { FolderCog, Globe, Play, Shield, Trash2 } from 'lucide-react';
import { invokeCmd } from '../lib/tauriBridge.js';
import { useI18n } from '../lib/i18n.js';

const DEFAULT_ISOLATION = {
  backend: 'appcontainer',
  mode: 'single',
  permissions: [],
  maxProcesses: 64,
};

export default function LibraryView({ library, onLaunch, onRefresh }) {
  const { t } = useI18n();
  const [pickingFor, setPickingFor] = useState(null);
  const [candidates, setCandidates] = useState([]);
  const [extractingIso, setExtractingIso] = useState(false);
  const [shieldFor, setShieldFor] = useState(null);
  const [policyDraft, setPolicyDraft] = useState(DEFAULT_ISOLATION);
  const [repReport, setRepReport] = useState(null);
  const [repLoading, setRepLoading] = useState(false);
  const [capabilities, setCapabilities] = useState({ vmSupported: false, appcontainerSupported: true });
  const [filterType, setFilterType] = useState('all');
  const [filterQuery, setFilterQuery] = useState('');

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

  const openExePicker = async (item) => {
    try {
      const list = await invokeCmd('scan_executables', {
        installPath: item.installPath,
        title: item.title,
      });
      setCandidates(list);
      setPickingFor(item);
    } catch (err) {
      alert(err.message);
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
      setCandidates(list);
      onRefresh();
    } catch (err) {
      alert(err?.message || String(err));
    } finally {
      setExtractingIso(false);
    }
  };

  const removeItem = async (item) => {
    await invokeCmd('remove_library_item', { itemId: item.id, deleteFiles: true });
    onRefresh();
  };

  const filteredLibrary = library.filter((item) => {
    if (filterType !== 'all' && item.itemType !== filterType) return false;
    if (filterQuery.trim()) {
      const q = filterQuery.trim().toLowerCase();
      return (
        item.title?.toLowerCase().includes(q) ||
        item.executablePath?.toLowerCase().includes(q)
      );
    }
    return true;
  });

  return (
    <div>
      <div className="header-row">
        <div>
          <h1 className="title">{t('libraryTitle')}</h1>
          <p className="subtitle">{t('librarySub')}</p>
        </div>
        {library.length > 0 && (
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
            {['all', 'pc', 'retro', 'android'].map((ft) => (
              <button
                key={ft}
                className={`btn ${filterType === ft ? 'btn-primary' : ''}`}
                style={{ padding: '6px 11px', fontSize: 12 }}
                onClick={() => setFilterType(ft)}
              >
                {ft === 'all' ? 'Todos' : ft.toUpperCase()}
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
        <div className="card" style={{ padding: 28, textAlign: 'center' }}>
          <p className="subtitle">{t('libraryEmpty')}</p>
        </div>
      ) : filteredLibrary.length === 0 ? (
        <div className="card" style={{ padding: 28, textAlign: 'center' }}>
          <p className="subtitle">No hay juegos que coincidan con el filtro.</p>
        </div>
      ) : (
        <div className="grid">
          {filteredLibrary.map((item) => (
            <div className="card" key={item.id}>
              {item.coverUrl && <img className="card-cover" src={item.coverUrl} alt={item.title} />}
              <div className="card-body">
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  <span className="badge">
                    {item.itemType === 'retro'
                      ? `RETRO · ${item.consoleSlug}`
                      : item.itemType === 'android'
                      ? 'ANDROID'
                      : 'PC'}
                  </span>
                  {item.status === 'needs_exe_selection' && (
                    <span className="badge badge-warn">Verify .exe</span>
                  )}
                  {item.itemType === 'pc' && (
                    <span
                      className={`badge ${
                        item.isolation?.backend === 'restricted' ? 'badge-warn' : ''
                      }`}
                    >
                      {item.isolation?.backend === 'vm'
                        ? (item.isolation?.mode || 'single') === 'single'
                          ? 'VM · Aislado'
                          : 'VM · Online'
                        : item.isolation?.backend === 'restricted'
                        ? (item.isolation?.mode || 'single') === 'single'
                          ? 'Restringido · menor aislamiento'
                          : 'Restringido · Online'
                        : (item.isolation?.mode || 'single') === 'single'
                        ? 'AppContainer · Aislado'
                        : 'AppContainer · Online'}
                    </span>
                  )}
                </div>
                <h3 className="card-title">{item.title}</h3>
                <p className="subtitle" style={{ fontSize: 12, wordBreak: 'break-all' }}>
                  {item.executablePath || t('noExeSelected')}
                </p>
                <div style={{ marginTop: 'auto', display: 'flex', flexDirection: 'column', gap: 8, paddingTop: 6 }}>
                  <div style={{ display: 'flex', gap: 8 }}>
                    <button
                      className="btn btn-success"
                      style={{ flex: 1 }}
                      onClick={() => launchWithMode(item, 'single')}
                    >
                      <Play size={14} /> {item.isInstaller ? t('runSetup') : 'Jugar (offline)'}
                    </button>
                    {item.itemType === 'pc' && !item.isInstaller && (
                      <button
                        className="btn"
                        title="Jugar online (permite internet, mantiene archivos y LAN bloqueados)"
                        onClick={() => launchWithMode(item, 'multi')}
                      >
                        <Globe size={14} /> Online
                      </button>
                    )}
                  </div>
                  <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
                    {item.itemType === 'pc' && (
                      <>
                        <button
                          className="btn"
                          style={{ flex: 1, padding: '6px 10px', fontSize: 11.5 }}
                          title="Aislamiento y permisos"
                          onClick={() => openIsolationModal(item)}
                        >
                          <Shield size={13} /> Seguridad
                        </button>
                        <button
                          className="btn"
                          style={{ padding: '6px 10px' }}
                          title="Change executable"
                          onClick={() => openExePicker(item)}
                        >
                          <FolderCog size={14} />
                        </button>
                      </>
                    )}
                    <button
                      className="btn btn-danger"
                      style={{ padding: '6px 10px' }}
                      title="Uninstall"
                      onClick={() => removeItem(item)}
                    >
                      <Trash2 size={14} />
                    </button>
                  </div>
                </div>
              </div>
            </div>
          ))}
        </div>
      )}

      {shieldFor && (
        <div className="modal-backdrop" onClick={() => setShieldFor(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()} style={{ maxWidth: 520 }}>
            <h3 style={{ marginTop: 0 }}>Aislamiento avanzado — {shieldFor.title}</h3>
            <p className="subtitle" style={{ fontSize: 12, marginBottom: 12 }}>
              Protege tus archivos, cuentas y PC de robos y ransomware. No protege contra un exploit del sistema o de los drivers.
            </p>

            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div>
                <div style={{ fontSize: 12, fontWeight: 700, marginBottom: 6 }}>Backend de ejecución</div>
                <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                  <button
                    className={`btn ${policyDraft.backend === 'appcontainer' ? 'btn-success' : ''}`}
                    style={{ flex: 1 }}
                    onClick={() => setPolicyDraft((p) => ({ ...p, backend: 'appcontainer' }))}
                  >
                    AppContainer (Recomendado)
                  </button>
                  <button
                    className={`btn ${policyDraft.backend === 'restricted' ? 'btn-success' : ''}`}
                    style={{ flex: 1 }}
                    onClick={() => setPolicyDraft((p) => ({ ...p, backend: 'restricted' }))}
                  >
                    Restringido (Modo compatible)
                  </button>
                  {capabilities.vmSupported && (
                    <button
                      className={`btn ${policyDraft.backend === 'vm' ? 'btn-success' : ''}`}
                      style={{ flex: 1 }}
                      onClick={() => setPolicyDraft((p) => ({ ...p, backend: 'vm' }))}
                    >
                      Windows Sandbox (VM)
                    </button>
                  )}
                </div>
                {policyDraft.backend === 'restricted' && (
                  <p className="subtitle" style={{ fontSize: 11, color: '#f59e0b', marginTop: 6 }}>
                    Restringido · menor aislamiento: permite lectura de ProgramData/otras unidades y no cierra red sin Firewall de administrador. Úsalo solo si AppContainer falla al arrancar.
                  </p>
                )}
              </div>

              <div>
                <div style={{ fontSize: 12, fontWeight: 700, marginBottom: 6 }}>Modo de red</div>
                <div style={{ display: 'flex', gap: 8 }}>
                  <button
                    className={`btn ${policyDraft.mode === 'single' ? 'btn-success' : ''}`}
                    style={{ flex: 1 }}
                    onClick={() => setPolicyDraft((p) => ({ ...p, mode: 'single' }))}
                  >
                    Singleplayer (Aislado)
                  </button>
                  <button
                    className={`btn ${policyDraft.mode === 'multi' ? 'btn-success' : ''}`}
                    style={{ flex: 1 }}
                    onClick={() => setPolicyDraft((p) => ({ ...p, mode: 'multi' }))}
                  >
                    Multiplayer (Online)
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

              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 6 }}>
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
      )}

      {pickingFor && (
        <div className="modal-backdrop" onClick={() => setPickingFor(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()}>
            <h3 style={{ marginTop: 0 }}>Select Executable — {pickingFor.title}</h3>
            <p className="subtitle" style={{ marginBottom: 14 }}>
              Choose the main game binary or setup installer:
            </p>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8, maxHeight: 300, overflowY: 'auto' }}>
              {candidates.length === 0 ? (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                  <p className="subtitle">No .exe files found in {pickingFor.installPath}</p>
                  <button
                    className="btn btn-primary"
                    disabled={extractingIso}
                    onClick={extractIso}
                  >
                    {extractingIso ? 'Extrayendo .iso...' : 'Extraer .iso en esta carpeta'}
                  </button>
                </div>
              ) : (
                candidates.map((c) => (
                  <button
                    key={c.path}
                    className="btn"
                    style={{ justifyContent: 'space-between' }}
                    onClick={() => chooseExe(c)}
                  >
                    <span>{c.name}</span>
                    <span className="badge">{c.isInstaller ? 'Installer' : 'Game'}</span>
                  </button>
                ))
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
