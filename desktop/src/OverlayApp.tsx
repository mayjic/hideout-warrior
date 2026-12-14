import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { Badge } from '@/components/ui/badge';
import { Card, CardContent } from '@/components/ui/card';
import { useObsidianTheme } from './lib/theme';
import type { CalibrationStatePayload, OverlayPayload, ScreenRect } from './types';

const TARGET_META: Record<string, { label: string; color: string }> = {
  alt_box: { label: 'ALT MARKET RATIO BOX', color: '#f5d88c' },
  want_box: { label: 'I WANT CURRENCY BOX', color: '#34d399' },
  have_box: { label: 'I HAVE CURRENCY BOX', color: '#60a5fa' },
  exchange_box: { label: 'CURRENCY EXCHANGE WINDOW', color: '#fbbf24' },
};

function toLogical(rect: ScreenRect, vb: ScreenRect, dpr: number) {
  const s = dpr > 0 ? dpr : 1;
  return {
    left: (rect.x - vb.x) / s,
    top: (rect.y - vb.y) / s,
    width: rect.w / s,
    height: rect.h / s,
  };
}

export function OverlayApp() {
  useObsidianTheme();

  const [data, setData] = useState<OverlayPayload | null>(null);
  const [calState, setCalState] = useState<CalibrationStatePayload | null>(null);
  const [dragStart, setDragStart] = useState<{ x: number; y: number } | null>(null);
  const [dragEnd, setDragEnd] = useState<{ x: number; y: number } | null>(null);

  useEffect(() => {
    document.body.classList.add('overlay-body');
    document.documentElement.style.background = 'transparent';
    document.body.style.background = 'transparent';

    const unlisten = listen<OverlayPayload>('overlay-update', (evt) => {
      setData(evt.payload);
    });
    const unlistenCal = listen<CalibrationStatePayload>('calibration-state', (evt) => {
      setCalState(evt.payload);
      if (evt.payload.phase !== 'snip') {
        setDragStart(null);
        setDragEnd(null);
      }
    });
    return () => {
      void unlisten.then((f) => f());
      void unlistenCal.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (calState?.phase !== 'snip') return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        void invoke('finish_box_calibration', { target: calState.target, rect: null });
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [calState]);

  const dpr = window.devicePixelRatio || 1;

  if (calState?.phase === 'countdown') {
    const meta = TARGET_META[calState.target] ?? TARGET_META.alt_box;
    return (
      <div className="fixed inset-0 pointer-events-none select-none flex items-start justify-center pt-10">
        <Card hud gem="alt">
          <CardContent className="px-7 py-5 text-center space-y-2">
            <div className="font-display text-xs tracking-wider" style={{ color: meta.color }}>
              CALIBRATING {meta.label}
            </div>
            <div className="text-sm font-mono text-[var(--text-primary)]">
              Switch to PoE 2 &amp; hold <strong className="text-[var(--accent-bright)]">Alt</strong> on Market Ratio...{' '}
              <span className="font-bold text-base text-[var(--green)]">{calState.remaining_sec}s</span>
            </div>
          </CardContent>
        </Card>
      </div>
    );
  }

  if (calState?.phase === 'snip' && calState.screenshot_data_url) {
    const meta = TARGET_META[calState.target] ?? TARGET_META.alt_box;
    const vb = calState.virtual_bounds;
    const selBox =
      dragStart && dragEnd
        ? {
            left: Math.min(dragStart.x, dragEnd.x),
            top: Math.min(dragStart.y, dragEnd.y),
            width: Math.abs(dragEnd.x - dragStart.x),
            height: Math.abs(dragEnd.y - dragStart.y),
          }
        : null;

    const cancelSnip = () => {
      setDragStart(null);
      setDragEnd(null);
      void invoke('finish_box_calibration', { target: calState.target, rect: null });
    };

    const finishSnip = (endPt: { x: number; y: number }) => {
      if (!dragStart) return;
      const lx = Math.min(dragStart.x, endPt.x);
      const ly = Math.min(dragStart.y, endPt.y);
      const lw = Math.abs(endPt.x - dragStart.x);
      const lh = Math.abs(endPt.y - dragStart.y);
      setDragStart(null);
      setDragEnd(null);
      if (lw < 12 || lh < 12) return;
      const rect: ScreenRect = {
        x: Math.round(vb.x + lx * dpr),
        y: Math.round(vb.y + ly * dpr),
        w: Math.round(lw * dpr),
        h: Math.round(lh * dpr),
      };
      void invoke('finish_box_calibration', { target: calState.target, rect });
    };

    return (
      <div
        className="fixed inset-0 pointer-events-auto cursor-crosshair select-none overflow-hidden"
        onMouseDown={(e) => {
          if (e.button !== 0) return;
          const pt = { x: e.clientX, y: e.clientY };
          setDragStart(pt);
          setDragEnd(pt);
        }}
        onMouseMove={(e) => {
          if (!dragStart) return;
          setDragEnd({ x: e.clientX, y: e.clientY });
        }}
        onMouseUp={(e) => {
          if (e.button !== 0) return;
          finishSnip({ x: e.clientX, y: e.clientY });
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          cancelSnip();
        }}
      >
        <img
          src={calState.screenshot_data_url}
          alt=""
          draggable={false}
          className="absolute inset-0 w-full h-full object-fill pointer-events-none"
        />
        <div className="absolute inset-0 bg-black/20 pointer-events-none" />

        <div className="absolute top-6 left-1/2 -translate-x-1/2 pointer-events-none">
          <Card hud gem="alt">
            <CardContent className="px-6 py-3.5 text-center space-y-1">
              <div className="font-display text-xs tracking-wider" style={{ color: meta.color }}>
                SCREEN FROZEN &mdash; DRAG {meta.label}
              </div>
              <div className="text-xs font-mono text-[var(--text-secondary)]">
                Click &amp; drag box &bull; ESC or Right-Click to cancel
              </div>
              {calState.is_black_frame && (
                <div className="text-xs font-semibold text-[var(--red)] pt-1">
                  Black screen detected &mdash; switch PoE 2 to Windowed Fullscreen (and disable HDR)
                </div>
              )}
            </CardContent>
          </Card>
        </div>

        {selBox && (
          <div
            style={{
              left: selBox.left,
              top: selBox.top,
              width: selBox.width,
              height: selBox.height,
              borderColor: meta.color,
            }}
            className="absolute border-2 bg-white/10 pointer-events-none"
          >
            <Badge variant="secondary" className="absolute -top-7 left-0 font-mono">
              {Math.round(selBox.width * dpr)} &times; {Math.round(selBox.height * dpr)} px
            </Badge>
          </div>
        )}
      </div>
    );
  }

  if (!data || !data.visible) {
    return null;
  }

  const vb = data.virtual_bounds;
  const altLog = toLogical(data.alt_box, vb, dpr);
  const wantLog = toLogical(data.want_box, vb, dpr);
  const haveLog = toLogical(data.have_box, vb, dpr);
  const exchangeLog = toLogical(data.exchange_box, vb, dpr);
  const plan = data.report?.plan_response?.plan ?? null;
  const sess = data.session_summary ?? null;
  const altCtx = sess?.alt_context ?? null;

  const tierRect = (bbox?: [number, number, number, number] | null) => {
    if (!bbox) return null;
    const [x1, y1, x2, y2] = bbox;
    const left = Math.min(altLog.left + 6, altLog.left + x1 / dpr - 14);
    const right = Math.max(altLog.left + altLog.width - 6, altLog.left + x2 / dpr + 14);
    return {
      left,
      top: altLog.top + y1 / dpr - 4,
      width: Math.max(48, right - left),
      height: Math.max(20, (y2 - y1) / dpr + 8),
    };
  };

  const buyHighlight = plan ? tierRect(plan.buy_tier.bbox) : null;
  const sellHighlight = plan ? tierRect(plan.sell_tier.bbox) : null;

  return (
    <div className="fixed inset-0 pointer-events-none select-none overflow-hidden">
      {/* Saved Calibration Region Outlines (F10) */}
      {data.show_boxes && (
        <>
          {[
            { r: altLog, label: 'ALT BOX', border: '#f5d88c' },
            { r: wantLog, label: 'I WANT', border: '#34d399' },
            { r: haveLog, label: 'I HAVE', border: '#60a5fa' },
            ...(data.beta_enabled && data.ocr_mode === 'session_beta'
              ? [{ r: exchangeLog, label: 'EXCHANGE WINDOW', border: '#fbbf24' }]
              : []),
          ].map(({ r, label, border }) => (
            <div
              key={label}
              style={{
                left: r.left,
                top: r.top,
                width: r.width,
                height: r.height,
                borderColor: border,
              }}
              className="absolute rounded-[6px] border-2 border-dashed bg-black/15 p-1.5"
            >
              <Badge variant="secondary">{label}</Badge>
            </div>
          ))}
        </>
      )}

      {/* Obsidian On-Tooltip Annotations */}
      {plan && (
        <>
          {/* Top Arbitrage Banner */}
          <div
            style={{
              left: Math.max(14, altLog.left + altLog.width / 2 - 250),
              top: Math.max(10, altLog.top - 84),
              width: 500,
            }}
            className="absolute"
          >
            <Card hud gem="alt">
              <CardContent className="px-5 py-3 text-center space-y-1">
                <div className="flex items-center justify-center gap-3">
                  <span className="font-display text-xs tracking-wider text-[var(--accent-bright)]">
                    {plan.strategy_label.toUpperCase()}
                  </span>
                  <Badge variant={plan.verdict === 'AVOID' ? 'destructive' : 'success'}>
                    {plan.verdict}
                  </Badge>
                </div>
                <div className="text-xs font-mono text-[var(--text-primary)]">
                  Buy ~{plan.recommended_buy_price} &rarr; Sell ~{plan.recommended_sell_price}{' '}
                  {plan.quote_name} |{' '}
                  <strong className={plan.roi_pct > 0 ? 'text-[var(--green)]' : 'text-[var(--red)]'}>
                    +{plan.roi_pct.toFixed(1)}% ROI
                  </strong>
                </div>
              </CardContent>
            </Card>
          </div>

          {/* Highlighted Buy Tier + Left Callout */}
          {buyHighlight && (
            <>
              <div
                style={buyHighlight}
                className="absolute rounded-[5px] border-2 border-[#34d399] bg-[#34d399]/15 shadow-[0_0_12px_rgba(52,211,153,0.45)]"
              />
              <div
                style={{
                  left: Math.max(10, altLog.left - 266),
                  top: buyHighlight.top - 10,
                  width: 252,
                }}
                className="absolute"
              >
                <Card hud gem="none">
                  <CardContent className="px-4 py-2.5 text-xs space-y-1">
                    <div className="flex items-center gap-2">
                      <Badge variant="success">BUY</Badge>
                      <span className="font-semibold text-[var(--green)] truncate">
                        {plan.item_name}
                      </span>
                    </div>
                    <div className="font-mono text-[var(--text-primary)]">
                      Target: {plan.recommended_buy_price} {plan.quote_name}
                    </div>
                  </CardContent>
                </Card>
              </div>
            </>
          )}

          {/* Highlighted Sell Tier + Left Callout */}
          {sellHighlight && (
            <>
              <div
                style={sellHighlight}
                className="absolute rounded-[5px] border-2 border-[var(--accent)] bg-[var(--accent-dim)] shadow-[0_0_12px_var(--accent-glow)]"
              />
              <div
                style={{
                  left: Math.max(10, altLog.left - 266),
                  top: sellHighlight.top - 10,
                  width: 252,
                }}
                className="absolute"
              >
                <Card hud gem="none">
                  <CardContent className="px-4 py-2.5 text-xs space-y-1">
                    <Badge variant="accent">SELL TARGET</Badge>
                    <div className="font-mono text-[var(--text-primary)]">
                      List: {plan.recommended_sell_price} {plan.quote_name}
                    </div>
                  </CardContent>
                </Card>
              </div>
            </>
          )}

          {/* Right Obsidian Profit Pathway Card */}
          <div
            style={{
              left: altLog.left + altLog.width + 14,
              top: altLog.top + altLog.height * 0.42,
              width: 380,
            }}
            className="absolute"
          >
            <Card hud gem="alt">
              <CardContent className="px-5 py-4 text-xs space-y-2">
                <div className="flex items-center justify-between border-b border-[var(--obsidian-rim)] pb-2">
                  <span className="font-display text-xs tracking-wider text-[var(--accent-bright)]">
                    PROFIT PATHWAY
                  </span>
                  <div className="flex items-center gap-1.5">
                    {altCtx && (
                      <Badge
                        variant={
                          altCtx.mode === 'EXIT'
                            ? 'success'
                            : altCtx.mode === 'QUEUE_CHECK'
                              ? 'accent'
                              : 'secondary'
                        }
                        className="font-mono"
                      >
                        {altCtx.mode}
                      </Badge>
                    )}
                    <Badge variant="secondary" className="font-mono">
                      {plan.whole_units}u CYCLE
                    </Badge>
                  </div>
                </div>
                {altCtx && altCtx.mode !== 'BUY' && (
                  <div className="rounded border border-[#fbbf24]/50 bg-[#261a0c] px-2.5 py-1.5 text-[11px] text-[#fde68a]">
                    <div className="font-semibold">{altCtx.headline}</div>
                    {altCtx.mode === 'EXIT' && (
                      <div className="font-mono text-[10px] text-[#bef264]">
                        Sell 1 &rarr; {plan.recommended_sell_price} {plan.quote_name} (Cost: {altCtx.avg_unit_cost.toFixed(2)})
                      </div>
                    )}
                  </div>
                )}
                {plan.step0_text && (
                  <div className="text-sky-300 leading-snug">
                    <strong>0.</strong> {plan.step0_text}
                  </div>
                )}
                <div className="text-[var(--text-primary)] leading-snug">
                  <strong className="text-[var(--green)]">1.</strong> {plan.step1_text}
                </div>
                <div className="text-[var(--text-primary)] leading-snug">
                  <strong className="text-[var(--accent-bright)]">2.</strong> {plan.step2_text}
                </div>
                {plan.whole_units > 1 && (
                  <div className="text-[11px] font-mono text-[#c7b89e] border-t border-dashed border-[var(--obsidian-rim)] pt-1.5">
                    <span className="text-[var(--accent)]">Partial (1u):</span> Sell 1 &rarr; ~{plan.recommended_sell_price} {plan.quote_name}
                  </div>
                )}
                <div className="font-mono text-[var(--green)] font-bold pt-0.5">
                  NET: +{plan.budget_profit_divine.toFixed(2)} Div (+{plan.budget_profit_exalt.toFixed(0)} Ex)
                </div>
                {plan.alt_hop_text && (
                  <div className="text-sky-300 border-t border-[var(--obsidian-rim)] pt-2 leading-snug">
                    {plan.alt_hop_text}
                  </div>
                )}
                {sess && (
                  <div className="flex items-center justify-between border-t border-[var(--obsidian-rim)] pt-2 font-mono text-[10px] text-[#c7b89e]">
                    <span>FREE: <strong className="text-[#ebe0cc]">{sess.available_budget.toFixed(0)}</strong></span>
                    <span>LOCKED: <strong className="text-[#fbbf24]">{sess.locked_capital.toFixed(0)}</strong></span>
                    <span>
                      P&amp;L:{' '}
                      <strong className={sess.realized_profit >= 0 ? 'text-[var(--green)]' : 'text-[var(--red)]'}>
                        {sess.realized_profit >= 0 ? '+' : ''}{sess.realized_profit.toFixed(1)}
                      </strong>
                    </span>
                  </div>
                )}
              </CardContent>
            </Card>
          </div>
        </>
      )}
    </div>
  );
}
