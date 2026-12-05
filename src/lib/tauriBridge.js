const isTauri = () => typeof window !== 'undefined' && Boolean(window.__TAURI_INTERNALS__);

export async function invokeCmd(cmd, args = {}) {
  if (!isTauri()) {
    throw new Error(`Tauri runtime required for "${cmd}"`);
  }
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke(cmd, args);
}

export async function listenEvent(event, handler) {
  if (!isTauri()) {
    return () => {};
  }
  const { listen } = await import('@tauri-apps/api/event');
  return listen(event, (e) => handler(e.payload));
}

export async function openFileDialog(options = {}) {
  if (!isTauri()) {
    return null;
  }
  const { open } = await import('@tauri-apps/plugin-dialog');
  return open(options);
}

export async function saveFileDialog(options = {}) {
  if (!isTauri()) {
    return null;
  }
  const { save } = await import('@tauri-apps/plugin-dialog');
  return save(options);
}

export async function onDeepLink(handler) {
  if (!isTauri()) {
    return () => {};
  }
  const { onOpenUrl } = await import('@tauri-apps/plugin-deep-link');
  return onOpenUrl(handler);
}
