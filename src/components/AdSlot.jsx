import React from 'react';
import { Sparkles } from 'lucide-react';

const AADS_UNIT_ID = '2463569';
const ADS_ENABLED = false; // Set to true to re-enable launcher ads after presentation video

/**
 * Non-intrusive side ad container synced with Hextapp's AADS unit (2463569).
 * Renders inside its own rail slot without pop-ups or blocking user interaction.
 */
export default function AdSlot({ placement = 'right', compact = false }) {
  if (!ADS_ENABLED) return null;

  const size = compact ? 'Adaptive' : '300x250';
  const aadsUrl = `https://acceptable.a-ads.com/${AADS_UNIT_ID}/?size=${size}`;

  return (
    <aside
      className={`ad-slot-card ${compact ? 'ad-slot-compact' : ''}`}
      data-ad-placement={placement}
      aria-label="Espacio patrocinado"
    >
      <div className="ad-slot-header">
        <span className="ad-slot-pill">
          <Sparkles size={10} /> Patrocinado
        </span>
        <span className="ad-slot-size">{compact ? 'Adaptive' : '300×250'}</span>
      </div>

      <iframe
        title={`hextapp-ad-${placement}`}
        data-aa={AADS_UNIT_ID}
        src={aadsUrl}
        style={{
          width: '100%',
          height: compact ? 96 : 250,
          border: 0,
          borderRadius: 10,
          overflow: 'hidden',
          backgroundColor: 'transparent',
          display: 'block',
        }}
        scrolling="no"
      />
    </aside>
  );
}
