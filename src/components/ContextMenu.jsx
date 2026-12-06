import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';

export default function ContextMenu({ menu, onClose }) {
  const ref = useRef(null);
  const [pos, setPos] = useState({ x: 0, y: 0 });

  useLayoutEffect(() => {
    if (!menu) return;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const rect = ref.current?.getBoundingClientRect();
    const w = rect?.width || 236;
    const h = rect?.height || 260;
    const x = Math.max(8, Math.min(menu.x, vw - w - 10));
    const y = Math.max(8, Math.min(menu.y, vh - h - 10));
    setPos({ x, y });
  }, [menu]);

  useEffect(() => {
    if (!menu) return;
    const handleClick = (e) => {
      if (ref.current && !ref.current.contains(e.target)) {
        onClose();
      }
    };
    const handleKey = (e) => {
      if (e.key === 'Escape') onClose();
    };
    const handleScroll = () => onClose();
    window.addEventListener('mousedown', handleClick);
    window.addEventListener('keydown', handleKey);
    window.addEventListener('scroll', handleScroll, true);
    window.addEventListener('resize', handleScroll);
    return () => {
      window.removeEventListener('mousedown', handleClick);
      window.removeEventListener('keydown', handleKey);
      window.removeEventListener('scroll', handleScroll, true);
      window.removeEventListener('resize', handleScroll);
    };
  }, [menu, onClose]);

  if (!menu) return null;

  return (
    <div
      ref={ref}
      className="hext-ctx-menu"
      style={{ left: pos.x, top: pos.y }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {menu.header && (
        <div className="hext-ctx-header">
          <span className="hext-ctx-title">{menu.header}</span>
          {menu.sub && <span className="hext-ctx-sub">{menu.sub}</span>}
        </div>
      )}
      {menu.items.map((entry, idx) => {
        if (entry.divider) {
          return <div key={`div-${idx}`} className="hext-ctx-divider" />;
        }
        const Icon = entry.icon;
        return (
          <button
            key={entry.id || `item-${idx}`}
            type="button"
            disabled={entry.disabled}
            className={`hext-ctx-item ${entry.danger ? 'hext-ctx-danger' : ''}`}
            onClick={() => {
              onClose();
              entry.onClick?.();
            }}
          >
            <span className="hext-ctx-left">
              {Icon && <Icon size={14} />}
              <span>{entry.label}</span>
            </span>
            {entry.shortcut && <span className="hext-ctx-shortcut">{entry.shortcut}</span>}
          </button>
        );
      })}
    </div>
  );
}
