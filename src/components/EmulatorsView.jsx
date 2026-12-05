import React, { useEffect, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  FileKey2,
  Gamepad2,
  Play,
  RefreshCw,
  Smartphone,
  Square,
} from 'lucide-react';
import { invokeCmd, openFileDialog } from '../lib/tauriBridge.js';
import { useI18n } from '../lib/i18n.js';

const EMULATOR_SYSTEMS = {
  retroarch: { label: 'MULTI-SYSTEM', mark: 'RA', icon: Gamepad2, theme: 'retroarch' },
  dolphin: { label: 'GAMECUBE / WII', mark: 'GC', icon: Gamepad2, theme: 'dolphin' },
  pcsx2: { label: 'PLAYSTATION 2', mark: 'PS2', icon: Gamepad2, theme: 'playstation' },
  ppsspp: { label: 'PSP · PLAYSTATION PORTABLE', mark: 'PSP', icon: Smartphone, theme: 'portable' },
  duckstation: { label: 'PLAYSTATION', mark: 'PS1', icon: Gamepad2, theme: 'playstation' },
  melonds: { label: 'NINTENDO DS', mark: 'DS', icon: Smartphone, theme: 'nintendo' },
  'android-adb': { label: 'ANDROID / ADB', mark: 'ADB', icon: Smartphone, theme: 'android' },
};

export default function EmulatorsView({ emulators, busyId, onInstallEmulator, onRefresh, onNotify }) {
  const { t } = useI18n();
  const [androidStatus, setAndroidStatus] = useState(null);
  const [selectedAvd, setSelectedAvd] = useState('');
  const [containerBusy, setContainerBusy] = useState(false);

  const refreshContainer = async () => {
    try {
      const s = await invokeCmd('get_android_container_status');
      setAndroidStatus(s);
      if (s.avds?.length && !selectedAvd) {
        setSelectedAvd(s.avds[0]);
      }
    } catch {
      // ignore outside Tauri
    }
  };

  useEffect(() => {
    refreshContainer();
  }, []);

  const handleImportBios = async () => {
    const selected = await openFileDialog({ multiple: false });
    if (!selected) return;
    try {
      const dest = await invokeCmd('import_bios_file', { sourcePath: selected });
      onNotify?.(`BIOS importada en ${dest}`, 'success');
      onRefresh();
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    }
  };

  const handleStartAndroid = async () => {
    setContainerBusy(true);
    try {
      await invokeCmd('start_android_container', { avdName: selectedAvd || null });
      onNotify?.('Contenedor Android iniciando...', 'info');
      setTimeout(refreshContainer, 2500);
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    } finally {
      setContainerBusy(false);
    }
  };

  const handleStopAndroid = async () => {
    setContainerBusy(true);
    try {
      await invokeCmd('stop_android_container');
      onNotify?.('Contenedor Android detenido.', 'info');
      setTimeout(refreshContainer, 1200);
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    } finally {
      setContainerBusy(false);
    }
  };

  const isRunning = (androidStatus?.runningDevices?.length || 0) > 0;

  return (
    <div>
      <div className="header-row">
        <div>
          <h1 className="title">{t('emulatorsTitle')}</h1>
          <p className="subtitle">{t('emulatorsSub')}</p>
        </div>
        <button className="btn btn-primary" onClick={handleImportBios}>
          <FileKey2 size={15} /> {t('importBios')}
        </button>
      </div>

      {/* ── Hextapp Android Container Card ── */}
      <div
        className="card"
        style={{
          padding: 18,
          marginBottom: 20,
          borderColor: isRunning ? 'rgba(16, 185, 129, 0.5)' : 'rgba(124, 58, 237, 0.4)',
          background: 'var(--panel)',
        }}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
            <div
              style={{
                width: 42,
                height: 42,
                borderRadius: 12,
                background: 'var(--accent-grad)',
                display: 'grid',
                placeItems: 'center',
                color: '#fff',
              }}
            >
              <Smartphone size={22} />
            </div>
            <div>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                <strong style={{ fontSize: 16 }}>Hextapp Android Container (AVD / ADB)</strong>
                {isRunning ? (
                  <span className="badge badge-ok">
                    ● Activo ({androidStatus.runningDevices.join(', ')})
                  </span>
                ) : (
                  <span className="badge">Apagado</span>
                )}
              </div>
              <p className="subtitle" style={{ marginTop: 3 }}>
                Arranca tu contenedor Android y ejecuta cualquier APK de tu Biblioteca automáticamente al pulsar Jugar.
              </p>
            </div>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            {androidStatus?.avds?.length > 0 && (
              <select
                className="select-pill"
                value={selectedAvd}
                onChange={(e) => setSelectedAvd(e.target.value)}
              >
                {androidStatus.avds.map((avd) => (
                  <option key={avd} value={avd}>
                    AVD: {avd}
                  </option>
                ))}
              </select>
            )}

            <button className="btn" onClick={refreshContainer} title="Actualizar estado">
              <RefreshCw size={14} />
            </button>

            {isRunning ? (
              <button className="btn btn-danger" disabled={containerBusy} onClick={handleStopAndroid}>
                <Square size={14} /> Detener
              </button>
            ) : (
              <button
                className="btn btn-primary"
                disabled={containerBusy || !androidStatus?.sdkFound}
                onClick={handleStartAndroid}
              >
                <Play size={14} /> {containerBusy ? 'Iniciando...' : 'Iniciar Contenedor'}
              </button>
            )}
          </div>
        </div>
      </div>

      {/* ── Retro & Bridge Emulators Grid ── */}
      <div className="grid">
        {emulators.map((emu) => {
          const system = EMULATOR_SYSTEMS[emu.id] || {
            label: 'EMULATOR',
            mark: emu.id.slice(0, 3).toUpperCase(),
            icon: Gamepad2,
            theme: 'default',
          };
          const SystemIcon = system.icon;

          return (
            <div className="card emulator-card" key={emu.id}>
              <div className="card-body">
                <div className="emulator-card-header">
                  <div className={`emulator-icon emulator-icon--${system.theme}`} aria-hidden="true">
                    <SystemIcon size={27} strokeWidth={1.7} />
                    <span className="emulator-icon-mark">{system.mark}</span>
                  </div>
                  <span className="emulator-system-label">{system.label}</span>
                  {emu.installed ? (
                    <span className="badge badge-ok">
                      <CheckCircle2 size={12} /> Instalado
                    </span>
                  ) : (
                    <span className="badge">No instalado</span>
                  )}
                </div>
                <h3 className="card-title">{emu.name}</h3>
                <p className="subtitle" style={{ flex: 1 }}>{emu.description}</p>

                {emu.requiresBios && (
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                    {emu.missingBios.length === 0 ? (
                      <span className="badge badge-ok">BIOS Lista</span>
                    ) : (
                      <span className="badge badge-warn">
                        <AlertTriangle size={12} /> Falta BIOS: {emu.missingBios.join(', ')}
                      </span>
                    )}
                  </div>
                )}

                <button
                  className={`btn ${emu.installed ? '' : 'btn-primary'}`}
                  disabled={!emu.supportedOnOs || busyId === emu.id}
                  onClick={() => onInstallEmulator(emu.id)}
                >
                  <Download size={14} />
                  {busyId === emu.id
                    ? 'Instalando...'
                    : emu.installed
                    ? 'Reinstalar / Actualizar'
                    : emu.supportedOnOs
                    ? 'Instalar Portátil'
                    : 'OS no soportado'}
                </button>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
