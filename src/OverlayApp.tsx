import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  Check,
  Copy,
  Crosshair,
  PauseCircle,
  X,
} from 'lucide-react';
import { Badge } from '@/components/ui';
import { CurrencyIcon } from '@/components/CurrencyIcon';
import { api, isTauri, subscribeAppEvents } from '@/lib/api';
import {
  copyToClipboard,
  formatAge,
  formatAssetName,
  formatInt,
  formatPct,
  formatSigned,
} from '@/lib/format';
import type { CalibrationState, OverlayPayload, ScreenRect } from '@/types';

interface DragBox {
  startX: number;
  startY: number;
  currentX: number;
  currentY: number;
}

function normalizeDrag(drag: DragBox): ScreenRect {
  const x = Math.min(drag.startX, drag.currentX);
  const y = Math.min(drag.startY, drag.currentY);
  const w = Math.abs(drag.currentX - drag.startX);
  const h = Math.abs(drag.currentY - drag.startY);
  return { x: Math.round(x), y: Math.round(y), w: Math.round(w), h: Math.round(h) };
}

export function OverlayApp() {
  const [overlay, setOverlay] = useState<OverlayPayload>({
    visible: false,
    altHeld: false,
    altPaused: false,
    sessionAwake: true,
    lingerSecs: 12,
    sticky: true,
    pinnedBook: null,
    pathways: [],
  });
  const [calibration, setCalibration] = useState<CalibrationState>({
    active: false,
    target: null,
    backgroundDataUrl: null,
  });
  const [lingerRemaining, setLingerRemaining] = useState<number | null>(null);
  const [dismissed, setDismissed] = useState(false);
  const [copiedLabel, setCopiedLabel] = useState<string | null>(null);
  const [nowMs, setNowMs] = useState<number>(() => Date.now());

  // Calibration drag-to-snip state
  const [drag, setDrag] = useState<DragBox | null>(null);
  const [selectedRect, setSelectedRect] = useState<ScreenRect | null>(null);
  const lingerTimerRef = useRef<number | null>(null);
  const prevScrollPagesRef = useRef<number>(0);

  // Subtle eyes-free audio tick each time Scroll-to-Scan captures a new settled page
  useEffect(() => {
    const scroll = overlay.walletScroll;
    if (!scroll || !scroll.active) {
      prevScrollPagesRef.current = 0;
      return;
    }
    if (scroll.pagesCaptured > prevScrollPagesRef.current) {
      prevScrollPagesRef.current = scroll.pagesCaptured;
      try {
        const AudioCtx =
          window.AudioContext ||
          (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
        if (AudioCtx) {
          const ctx = new AudioCtx();
          const now = ctx.currentTime;
          const osc = ctx.createOscillator();
          const gain = ctx.createGain();
          osc.type = 'sine';
          osc.frequency.setValueAtTime(987.77, now);
          gain.gain.setValueAtTime(0.055, now);
          gain.gain.exponentialRampToValueAtTime(0.001, now + 0.09);
          osc.connect(gain);
          gain.connect(ctx.destination);
          osc.start(now);
          osc.stop(now + 0.09);
          window.setTimeout(() => void ctx.close().catch(() => {}), 150);
        }
      } catch {
        // Ignore WebView audio autoplay restrictions
      }
    }
  }, [overlay.walletScroll?.active, overlay.walletScroll?.pagesCaptured]);

  useEffect(() => {
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, []);

  // Load initial overlay state & subscribe to Tauri overlay/calibration events
  useEffect(() => {
    if (!isTauri()) return;

    void api
      .getOverlayState()
      .then((initial) => {
        setOverlay(initial);
        setDismissed(false);
      })
      .catch(() => {});

    let cleanup: (() => void) | undefined;
    void subscribeAppEvents({
      onOverlayUpdate: (payload) => {
        setOverlay(payload);
        setDismissed(false);
      },
      onLiveScan: (payload) => {
        setOverlay((prev) => ({
          ...prev,
          visible: true,
          pinnedBook: payload.pinnedBook,
          pathways: payload.pathways,
        }));
        setDismissed(false);
      },
      onCalibrationState: (state) => {
        setCalibration(state);
        setDrag(null);
        setSelectedRect(null);
      },
    }).then((fn) => {
      cleanup = fn;
    });

    return () => {
      cleanup?.();
    };
  }, []);

  // Manage linger countdown when Alt is released and sticky is false
  useEffect(() => {
    if (lingerTimerRef.current !== null) {
      window.clearInterval(lingerTimerRef.current);
      lingerTimerRef.current = null;
    }

    if (!overlay.visible || overlay.sticky || overlay.altHeld) {
      setLingerRemaining(null);
      return;
    }

    let remaining = Math.max(1, overlay.lingerSecs);
    setLingerRemaining(remaining);
    lingerTimerRef.current = window.setInterval(() => {
      remaining -= 1;
      if (remaining <= 0) {
        if (lingerTimerRef.current !== null) {
          window.clearInterval(lingerTimerRef.current);
          lingerTimerRef.current = null;
        }
        setLingerRemaining(0);
        setDismissed(true);
      } else {
        setLingerRemaining(remaining);
      }
    }, 1000);

    return () => {
      if (lingerTimerRef.current !== null) {
        window.clearInterval(lingerTimerRef.current);
        lingerTimerRef.current = null;
      }
    };
  }, [overlay.visible, overlay.sticky, overlay.altHeld, overlay.lingerSecs, overlay.pinnedBook?.timestampMs]);

  // Esc key cancels calibration overlay cleanly
  useEffect(() => {
    if (!calibration.active) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setCalibration({ active: false, target: null, backgroundDataUrl: null });
        setDrag(null);
        setSelectedRect(null);
        void api.cancelCalibration();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [calibration.active]);

  const handleConfirmSnip = useCallback(
    async (rect: ScreenRect) => {
      if (!calibration.target || rect.w < 12 || rect.h < 12) return;
      const originX = calibration.originX ?? 0;
      const originY = calibration.originY ?? 0;
      const sx = calibration.screenWidth
        ? calibration.screenWidth / Math.max(1, window.innerWidth)
        : 1;
      const sy = calibration.screenHeight
        ? calibration.screenHeight / Math.max(1, window.innerHeight)
        : 1;
      const scaledRect: ScreenRect = {
        x: originX + Math.round(rect.x * sx),
        y: originY + Math.round(rect.y * sy),
        w: Math.round(rect.w * sx),
        h: Math.round(rect.h * sy),
      };
      try {
        await api.completeCalibration(calibration.target, scaledRect);
      } catch {
        void api.cancelCalibration();
      } finally {
        setCalibration({ active: false, phase: 'idle', remainingSec: 0, target: null, backgroundDataUrl: null });
        setDrag(null);
        setSelectedRect(null);
      }
    },
    [calibration.target, calibration.originX, calibration.originY, calibration.screenWidth, calibration.screenHeight]
  );

  const handleDismissHud = useCallback(() => {
    setDismissed(true);
    void api.dismissOverlay();
  }, []);

  // =========================================================================
  // MODE 0: Pre-Capture Countdown Pill (Click-through enabled)
  // =========================================================================
  if (calibration.active && calibration.phase === 'countdown') {
    return (
      <div className="pointer-events-none fixed inset-0 z-50 flex items-start justify-center pt-10">
        <div className="flex items-center gap-3 rounded-full border border-[#d4af37]/55 bg-[#09090b]/95 px-5 py-2.5 text-[13px] text-[#fafafa] shadow-2xl">
          <Crosshair className="h-4 w-4 animate-pulse text-[#d4af37]" />
          <span>
            Capturing <strong className="text-[#e5c354]">{calibration.target}</strong> in{' '}
            <strong className="mono text-[15px] text-[#34d399]">
              {calibration.remainingSec ?? 0}s
            </strong>{' '}
            &mdash; switch to PoE 2 &amp; hold Alt over Market Ratio
          </span>
        </div>
      </div>
    );
  }

  // =========================================================================
  // MODE 1: Frozen-Screen Drag-to-Snip Calibration Overlay
  // =========================================================================
  if (calibration.active) {
    const activeRect = drag ? normalizeDrag(drag) : selectedRect;
    const originX = calibration.originX ?? 0;
    const originY = calibration.originY ?? 0;
    const sx = calibration.screenWidth
      ? calibration.screenWidth / Math.max(1, window.innerWidth)
      : 1;
    const sy = calibration.screenHeight
      ? calibration.screenHeight / Math.max(1, window.innerHeight)
      : 1;
    const activePhysicalRect = activeRect
      ? {
          x: originX + Math.round(activeRect.x * sx),
          y: originY + Math.round(activeRect.y * sy),
          w: Math.round(activeRect.w * sx),
          h: Math.round(activeRect.h * sy),
        }
      : null;

    return (
      <div
        className="fixed inset-0 z-50 h-screen w-screen cursor-crosshair select-none overflow-hidden bg-black/55"
        style={
          calibration.backgroundDataUrl
            ? {
                backgroundImage: `url(${calibration.backgroundDataUrl})`,
                backgroundSize: '100% 100%',
              }
            : undefined
        }
        onMouseDown={(e) => {
          if (e.button !== 0) return;
          setSelectedRect(null);
          setDrag({
            startX: e.clientX,
            startY: e.clientY,
            currentX: e.clientX,
            currentY: e.clientY,
          });
        }}
        onMouseMove={(e) => {
          if (!drag) return;
          setDrag((prev) =>
            prev ? { ...prev, currentX: e.clientX, currentY: e.clientY } : null
          );
        }}
        onMouseUp={() => {
          if (!drag) return;
          const rect = normalizeDrag(drag);
          setDrag(null);
          if (rect.w >= 12 && rect.h >= 12) {
            setSelectedRect(rect);
          }
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          setCalibration({ active: false, phase: 'idle', remainingSec: 0, target: null, backgroundDataUrl: null });
          setDrag(null);
          setSelectedRect(null);
          void api.cancelCalibration();
        }}
      >
        {/* Dimmer scrim */}
        <div className="pointer-events-none absolute inset-0 bg-black/45" />

        {/* Top Instruction Pill */}
        <div
          onMouseDown={(e) => e.stopPropagation()}
          onMouseUp={(e) => e.stopPropagation()}
          className="pointer-events-auto fixed top-5 left-1/2 z-20 flex -translate-x-1/2 flex-wrap items-center justify-center gap-3 rounded-full border border-[#d4af37]/45 bg-[#111113]/95 px-4 py-2 text-[12.5px] text-[#fafafa] shadow-2xl"
        >
          <Crosshair className="h-4 w-4 text-[#d4af37]" />
          <span>
            Drag to draw <strong className="text-[#e5c354]">{calibration.target}</strong> override
            box
          </span>
          {calibration.isBlackFrame && (
            <span className="rounded-full border border-[#fbbf24]/40 bg-[#fbbf24]/15 px-2.5 py-0.5 text-[11px] font-medium text-[#fbbf24]">
              Black capture — switch PoE 2 to Windowed Fullscreen
            </span>
          )}
          {!calibration.backgroundDataUrl && (
            <span className="rounded-full border border-[#f43f5e]/40 bg-[#f43f5e]/15 px-2.5 py-0.5 text-[11px] font-medium text-[#fecdd3]">
              Screenshot unavailable — press Esc to cancel
            </span>
          )}
          {activePhysicalRect && (
            <span className="mono rounded bg-[#0c0c0e] px-2 py-0.5 text-[11px] text-[#e5c354]">
              ({activePhysicalRect.x}, {activePhysicalRect.y}) {activePhysicalRect.w}&times;{activePhysicalRect.h}
            </span>
          )}
          <button
            type="button"
            onClick={() => {
              setCalibration({ active: false, target: null, backgroundDataUrl: null });
              void api.cancelCalibration();
            }}
            className="rounded-full border border-[#27272a] bg-[#1a1a1f] px-2.5 py-0.5 text-[11px] text-[#a1a1aa] hover:text-[#fafafa] cursor-pointer"
          >
            Esc / Right-Click to Cancel
          </button>
        </div>

        {/* Selection Box */}
        {activeRect && (
          <div
            className="pointer-events-none fixed z-10 border-2 border-[#d4af37] bg-[#d4af37]/12 shadow-[0_0_0_9999px_rgba(0,0,0,0.35)]"
            style={{
              left: activeRect.x,
              top: activeRect.y,
              width: activeRect.w,
              height: activeRect.h,
            }}
          />
        )}

        {/* Confirm Bar once mouse released */}
        {selectedRect && !drag && (
          <div
            onMouseDown={(e) => e.stopPropagation()}
            onMouseUp={(e) => e.stopPropagation()}
            className="pointer-events-auto fixed z-30 flex items-center gap-2 rounded-[10px] border border-[#d4af37]/45 bg-[#111113] p-2 shadow-2xl"
            style={{
              left: Math.min(window.innerWidth - 230, Math.max(12, selectedRect.x)),
              top: Math.min(
                window.innerHeight - 60,
                selectedRect.y + selectedRect.h + 10
              ),
            }}
          >
            <button
              type="button"
              onClick={() => void handleConfirmSnip(selectedRect)}
              className="inline-flex items-center gap-1.5 rounded-[7px] border border-[#d4af37]/40 bg-[#d4af37]/20 px-3 py-1.5 text-[12px] font-medium text-[#f6e08b] hover:bg-[#d4af37]/30 cursor-pointer"
            >
              <Check className="h-3.5 w-3.5" />
              Save Override
            </button>
            <button
              type="button"
              onClick={() => setSelectedRect(null)}
              className="inline-flex items-center gap-1 rounded-[7px] border border-[#27272a] bg-[#141417] px-2.5 py-1.5 text-[12px] text-[#a1a1aa] hover:text-[#fafafa] cursor-pointer"
            >
              Redraw
            </button>
          </div>
        )}
      </div>
    );
  }

  // =========================================================================
  // MODE 2: Transparent Click-Through Live Pathway HUD
  // =========================================================================
  const showCard = overlay.visible && !dismissed && overlay.pinnedBook !== null;
  const book = overlay.pinnedBook;
  const taker = overlay.pathways.find((p) => p.mode.toUpperCase() === 'TAKER') ?? overlay.pathways[0];
  const maker = overlay.pathways.find((p) => p.mode.toUpperCase() === 'MAKER') ?? overlay.pathways[1];
  const best =
    maker && taker
      ? maker.profitPer10kGold >= taker.profitPer10kGold
        ? maker
        : taker
      : maker ?? taker ?? null;
  const bestLeg = best?.legs[0];
  const hasBait = overlay.pathways.some((p) => p.legs.some((l) => l.baitWallWarning));

  return (
    <div className="pointer-events-none fixed inset-0 flex flex-col items-end justify-start gap-2.5 bg-transparent p-4">
      {/* Alt-Paused / Session-Awake Status Pill */}
      {(overlay.altPaused || overlay.sessionAwake) && (
        <div className="flex items-center gap-2 rounded-full border border-[#27272a] bg-[#09090b]/90 px-3 py-1 text-[11px] font-medium text-[#e4e4e7] shadow-lg backdrop-blur-md">
          {overlay.altPaused ? (
            <>
              <PauseCircle className="h-3.5 w-3.5 text-[#fbbf24]" />
              <span className="text-[#fbbf24]">Alt-Paused (Slots Protected)</span>
            </>
          ) : (
            <>
              <span className="h-2 w-2 rounded-full bg-[#10b981] shadow-[0_0_8px_rgba(16,185,129,0.7)]" />
              <span>Hideout Warrior Active</span>
            </>
          )}
        </div>
      )}

      {/* Live Scroll-to-Scan (F7) Page Counter Pill */}
      {overlay.walletScroll?.active && (
        <div className="flex items-center gap-2.5 rounded-full border border-[#d4af37]/65 bg-[#09090b]/95 px-3.5 py-1.5 text-[11.5px] font-medium text-[#fafafa] shadow-[0_8px_28px_rgba(0,0,0,0.75)] backdrop-blur-md">
          <span className="h-2 w-2 animate-pulse rounded-full bg-[#e5c354] shadow-[0_0_10px_rgba(229,195,84,0.85)]" />
          {overlay.walletScroll.phase === 'merging' ? (
            <span className="text-[#f6e08b]">
              Scroll-to-Scan &middot; Finishing OCR ({overlay.walletScroll.pagesProcessed}/
              {overlay.walletScroll.pagesCaptured} pages)&hellip;
            </span>
          ) : (
            <span>
              <strong className="text-[#e5c354]">Scroll-to-Scan</strong> &middot; Page{' '}
              <strong className="mono text-[#34d399]">{overlay.walletScroll.pagesCaptured}</strong>{' '}
              ({overlay.walletScroll.itemsFound} items) &mdash; scroll slowly,{' '}
              <strong className="text-[#e5c354]">F7</strong> to finish
            </span>
          )}
        </div>
      )}

      {/* Compact Sticky Live Pathway HUD Card */}
      {showCard && book && (
        <div className="pointer-events-auto w-[348px] rounded-[12px] border border-[#d4af37]/38 bg-[#09090b]/94 p-3.5 text-[#fafafa] shadow-[0_16px_42px_rgba(0,0,0,0.72),inset_0_1px_0_rgba(212,175,55,0.16)] backdrop-blur-md">
          {/* Header */}
          <div className="flex items-start justify-between gap-2">
            <div className="flex min-w-0 items-center gap-2">
              <CurrencyIcon
                assetId={book.haveAsset}
                displayName={book.haveName}
                iconUrl={book.haveIconUrl}
                size="sm"
              />
              <ArrowRight className="h-3 w-3 shrink-0 text-[#d4af37]" />
              <CurrencyIcon
                assetId={book.wantAsset}
                displayName={book.wantName}
                iconUrl={book.wantIconUrl}
                size="sm"
              />
              <div className="min-w-0">
                <div className="truncate text-[12.5px] font-semibold text-[#fafafa]">
                  {formatAssetName(book.haveAsset, book.haveName)} &rarr;{' '}
                  {formatAssetName(book.wantAsset, book.wantName)}
                </div>
                <div className="mono text-[10px] text-[#71717a]">
                  {formatAge(book.timestampMs, nowMs)} &middot;{' '}
                  {overlay.sticky
                    ? 'Sticky'
                    : lingerRemaining !== null
                      ? `Fades in ${lingerRemaining}s`
                      : `${overlay.lingerSecs}s linger`}
                </div>
              </div>
            </div>

            <button
              type="button"
              onClick={handleDismissHud}
              className="rounded p-1 text-[#71717a] hover:bg-[#1a1a1f] hover:text-[#fafafa] cursor-pointer"
              title="Dismiss HUD"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>

          {/* Bait-Wall Warning */}
          {hasBait && (
            <div className="mt-2.5 flex items-center gap-1.5 rounded-[7px] border border-[#f43f5e]/35 bg-[#f43f5e]/12 px-2.5 py-1 text-[11px] text-[#fecdd3]">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-[#fb7185]" />
              <span>Bait-wall detected on top tier — using clean depth.</span>
            </div>
          )}

          {/* Recommended Exact Want : Have Ratio */}
          {best && bestLeg && (
            <div className="mt-2.5 rounded-[9px] border border-[#27272a] bg-[#111113] p-2.5">
              <div className="flex items-center justify-between">
                <Badge variant="gold">{best.mode} OPTIMAL</Badge>
                <span className="mono text-[11.5px] font-semibold text-[#34d399]">
                  {formatPct(best.roiPct)} ROI
                </span>
              </div>

              <div className="mt-2 flex items-center justify-between gap-2">
                <div className="mono text-[16px] font-semibold text-[#fafafa]">
                  {formatInt(bestLeg.wantQty)}{' '}
                  <span className="text-[#d4af37]">:</span>{' '}
                  {formatInt(bestLeg.haveQty)}
                </div>
                <button
                  type="button"
                  onClick={async () => {
                    const txt = `${Math.round(bestLeg.wantQty)} : ${Math.round(bestLeg.haveQty)}`;
                    await copyToClipboard(txt);
                    setCopiedLabel(txt);
                    window.setTimeout(() => setCopiedLabel(null), 1500);
                  }}
                  className="inline-flex items-center gap-1 rounded-[6px] border border-[#d4af37]/35 bg-[#d4af37]/15 px-2 py-1 text-[11px] font-medium text-[#f6e08b] hover:bg-[#d4af37]/25 cursor-pointer"
                >
                  <Copy className="h-3 w-3" />
                  {copiedLabel ? 'Copied!' : 'Copy'}
                </button>
              </div>

              <div className="mono mt-2 flex items-center justify-between border-t border-[#1e1e22] pt-1.5 text-[11px] text-[#a1a1aa]">
                <span>Gold: {formatInt(best.totalGold)} g</span>
                <span className="text-[#e5c354]">
                  {formatSigned(best.profitPer10kGold, ' ex/10k', 1)}
                </span>
              </div>
            </div>
          )}

          {overlay.tradePlan && (
            <div className="mt-2 rounded-[8px] border border-[#27272a] bg-[#141417] px-2.5 py-2 text-[10.5px]">
              <div className="flex items-center justify-between">
                <Badge variant={overlay.tradePlan.verdict === 'FLIP' ? 'emerald' : 'amber'}>
                  {overlay.tradePlan.verdict}
                </Badge>
                <span className="text-[#a1a1aa]">{overlay.tradePlan.verdictReason}</span>
              </div>
              <div className="mono mt-1 truncate text-[#fafafa]">{overlay.tradePlan.step1Text}</div>
            </div>
          )}

          {/* Compact Taker vs Maker strip */}
          {taker && maker && (
            <div className="mono mt-2 grid grid-cols-2 gap-1.5 text-[10.5px]">
              <div className="rounded-[7px] border border-[#1e1e22] bg-[#141417] px-2 py-1.5">
                <div className="text-[#71717a]">TAKER</div>
                <div className="font-semibold text-[#fafafa]">
                  {formatInt(taker.legs[0]?.wantQty ?? taker.outputQty)}:
                  {formatInt(taker.legs[0]?.haveQty ?? taker.inputQty)}{' '}
                  <span className="text-[#34d399]">({formatPct(taker.roiPct)})</span>
                </div>
              </div>
              <div className="rounded-[7px] border border-[#1e1e22] bg-[#141417] px-2 py-1.5">
                <div className="text-[#71717a]">MAKER</div>
                <div className="font-semibold text-[#fafafa]">
                  {formatInt(maker.legs[0]?.wantQty ?? maker.outputQty)}:
                  {formatInt(maker.legs[0]?.haveQty ?? maker.inputQty)}{' '}
                  <span className="text-[#e5c354]">({formatPct(maker.roiPct)})</span>
                </div>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

export default OverlayApp;
