import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { Badge } from '@/components/ui/8bit/badge';
import { Card, CardContent } from '@/components/ui/8bit/card';
import type { CalibrationStatePayload, OverlayPayload, ScreenRect } from './types';

const TARGET_META: Record<string, { label: string; color: string }> = {
  alt_box: { label: 'ALT MARKET RATIO BOX', color: '#e3c47a' },
  want_box: { label: 'I WANT CURRENCY BOX', color: '#4ade80' },
  have_box: { label: 'I HAVE CURRENCY BOX', color: '#38bdf8' },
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
  const [data, setData] = useState<OverlayPayload | null>(null);
  const [calState, setCalState] = useState<CalibrationStatePayload | null>(null);
  const [dragStart, setDragStart] = useState<{ x: number; y: number } | null>(null);
  const [dragEnd, setDragEnd] = useState<{ x: number; y: number } | null>(null);

  useEffect(() => {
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
        <Card font="normal" className="bg-[#14100c]/95 shadow-2xl border-2 border-[#e3c47a]">
          <CardContent font="normal" className="px-6 py-4 text-center space-y-2">
            <div className="retro text-xs" style={{ color: meta.color }}>
              CALIBRATING {meta.label}
            </div>
            <div className="text-sm font-mono text-[#ebe0cc]">
              Switch to PoE 2 &amp; hold <strong className="text-[#f4d78b]">Alt</strong> on Market Ratio...{' '}
              <span className="retro text-base text-[#4ade80]">{calState.remaining_sec}s</span>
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
      if (lw < 12 || lh < 12) {
        return;
      }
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
        <div className="absolute inset-0 bg-black/45 pointer-events-none" />

        <div className="absolute top-6 left-1/2 -translate-x-1/2 pointer-events-none">
          <Card font="normal" className="bg-[#14100c]/95 border-2 border-[#e3c47a] shadow-2xl">
            <CardContent font="normal" className="px-5 py-2.5 text-center space-y-1">
              <div className="retro text-[11px]" style={{ color: meta.color }}>
                SCREEN FROZEN — DRAG {meta.label}
              </div>
              <div className="text-[11px] font-mono text-[#c7b89e]">
                Click &amp; drag box &bull; ESC or Right-Click to cancel
              </div>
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
            <Badge
              font="normal"
              variant="secondary"
              className="absolute -top-6 left-0 font-mono text-[10px] px-1.5 py-0.5"
            >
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
  const plan = data.report?.plan_response?.plan ?? null;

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
            { r: altLog, label: 'ALT BOX', border: '#e3c47a' },
            { r: wantLog, label: 'I WANT', border: '#4ade80' },
            { r: haveLog, label: 'I HAVE', border: '#38bdf8' },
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
              className="absolute border-2 border-dashed bg-black/15 p-1"
            >
              <Badge font="normal" variant="secondary" className="text-[10px] px-1.5 py-0.5">
                {label}
              </Badge>
            </div>
          ))}
        </>
      )}

      {/* Official 8bitcn On-Tooltip Annotations */}
      {plan && (
        <>
          {/* Top Arbitrage Banner */}
          <div
            style={{
              left: Math.max(14, altLog.left + altLog.width / 2 - 245),
              top: Math.max(10, altLog.top - 78),
              width: 490,
            }}
            className="absolute px-2"
          >
            <Card font="normal" className="bg-[#14100c]/95 shadow-2xl">
              <CardContent font="normal" className="px-4 py-2 text-center space-y-1">
                <div className="flex items-center justify-center gap-3">
                  <span className="retro text-[10px] text-[#f4d78b]">
                    {plan.strategy_label.toUpperCase()}
                  </span>
                  <Badge
                    font="normal"
                    variant={plan.verdict === 'AVOID' ? 'destructive' : 'default'}
                    className={
                      plan.verdict === 'AVOID'
                        ? 'text-[10px]'
                        : 'bg-emerald-700 border-emerald-700 text-emerald-50 text-[10px]'
                    }
                  >
                    {plan.verdict}
                  </Badge>
                </div>
                <div className="text-xs font-mono text-[#ebe0cc]">
                  Buy ~{plan.recommended_buy_price} &rarr; Sell ~{plan.recommended_sell_price}{' '}
                  {plan.quote_name} |{' '}
                  <strong className={plan.roi_pct > 0 ? 'text-[#4ade80]' : 'text-[#f87171]'}>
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
                className="absolute border-2 border-[#4ade80] bg-[#4ade80]/15 shadow-[0_0_12px_rgba(74,222,128,0.45)]"
              />
              <div
                style={{
                  left: Math.max(10, altLog.left - 262),
                  top: buyHighlight.top - 10,
                  width: 248,
                }}
                className="absolute px-2"
              >
                <Card font="normal" className="bg-[#14100c]/95 shadow-xl">
                  <CardContent font="normal" className="px-3 py-2 text-[10px] leading-relaxed space-y-1">
                    <div className="flex items-center gap-2.5">
                      <Badge
                        font="normal"
                        className="bg-emerald-700 border-emerald-700 text-emerald-50 text-[10px]"
                      >
                        BUY
                      </Badge>
                      <span className="font-bold text-[#4ade80] truncate">
                        {plan.item_name}
                      </span>
                    </div>
                    <div className="font-mono text-[#ebe0cc]">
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
                className="absolute border-2 border-[#e3c47a] bg-[#e3c47a]/15 shadow-[0_0_12px_rgba(227,196,122,0.45)]"
              />
              <div
                style={{
                  left: Math.max(10, altLog.left - 262),
                  top: sellHighlight.top - 10,
                  width: 248,
                }}
                className="absolute px-2"
              >
                <Card font="normal" className="bg-[#14100c]/95 shadow-xl">
                  <CardContent font="normal" className="px-3 py-2 text-[10px] leading-relaxed space-y-1">
                    <div className="flex items-center gap-2.5">
                      <Badge font="normal" variant="secondary" className="text-[10px] text-[#f4d78b]">
                        SELL TARGET
                      </Badge>
                    </div>
                    <div className="font-mono text-[#ebe0cc]">
                      List: {plan.recommended_sell_price} {plan.quote_name}
                    </div>
                  </CardContent>
                </Card>
              </div>
            </>
          )}

          {/* Right Official 8bitcn Profit Pathway Card */}
          <div
            style={{
              left: altLog.left + altLog.width + 14,
              top: altLog.top + altLog.height * 0.42,
              width: 372,
            }}
            className="absolute px-2"
          >
            <Card font="normal" className="bg-[#14100c]/95 shadow-2xl">
              <CardContent font="normal" className="p-3.5 text-[10px] leading-relaxed space-y-2">
                <div className="flex items-center justify-between border-b-2 border-[#6e552c] pb-1.5">
                  <span className="retro text-[10px] text-[#f4d78b]">
                    PROFIT PATHWAY
                  </span>
                  <Badge font="normal" variant="secondary" className="font-mono text-[10px]">
                    {plan.whole_units}u CYCLE
                  </Badge>
                </div>
                <div className="text-[#ebe0cc] leading-snug">
                  <strong className="text-[#4ade80]">1.</strong> {plan.step1_text}
                </div>
                <div className="text-[#ebe0cc] leading-snug">
                  <strong className="text-[#e3c47a]">2.</strong> {plan.step2_text}
                </div>
                <div className="font-mono text-[#4ade80] font-bold pt-0.5">
                  NET: +{plan.budget_profit_divine.toFixed(2)} Div (+{plan.budget_profit_exalt.toFixed(0)} Ex)
                </div>
                {plan.alt_hop_text && (
                  <div className="text-[#38bdf8] border-t border-[#4a3922] pt-1.5 leading-snug">
                    {plan.alt_hop_text}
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
