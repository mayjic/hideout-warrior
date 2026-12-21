import { useEffect, useState } from 'react';
import { Camera, Check, Layers, Plus, RefreshCw, Square, Trash2, X } from 'lucide-react';
import { Badge, Button, Input } from '@/components/ui';
import { CurrencyCombobox } from '@/components/CurrencyCombobox';
import { CurrencyIcon } from '@/components/CurrencyIcon';
import { api, isTauri, subscribeAppEvents } from '@/lib/api';
import { formatAssetName, normalizeAssetKey } from '@/lib/format';
import type {
  CurrencyCatalogItem,
  WalletScrollScanStatus,
  WalletSeedCandidate,
  WalletSummary,
} from '@/types';

export interface StashPickerModalProps {
  open: boolean;
  currencyCatalog: CurrencyCatalogItem[];
  initialCandidates?: WalletSeedCandidate[] | null;
  initialPagesCaptured?: number;
  onClearInitial?: () => void;
  onClose: () => void;
  onConfirm: (wallet: WalletSummary) => void;
  onNotify: (msg: string, tone?: 'gold' | 'emerald' | 'rose' | 'zinc') => void;
}

type WizardStep = 'intro' | 'countdown' | 'scanning' | 'scroll-scanning' | 'review';

interface EditableSeed {
  id: string;
  assetId: string;
  displayName: string;
  qty: string;
  confidence: number;
}

function playCaptureBeep() {
  try {
    const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return;
    const ctx = new AudioCtx();
    const now = ctx.currentTime;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = 'sine';
    osc.frequency.setValueAtTime(880, now);
    osc.frequency.setValueAtTime(1174.66, now + 0.08);
    gain.gain.setValueAtTime(0.08, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + 0.22);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.22);
    window.setTimeout(() => void ctx.close().catch(() => {}), 300);
  } catch {
    // Ignore audio errors if WebView blocks autoplay
  }
}

function toEditableRows(candidates: WalletSeedCandidate[]): EditableSeed[] {
  return candidates.map((c, idx) => ({
    id: `${c.assetId}-${idx}`,
    assetId: c.assetId,
    displayName: formatAssetName(c.assetId, c.displayName),
    qty: String(c.detectedQty),
    confidence: c.confidence,
  }));
}

function mergeEditableRows(
  existing: EditableSeed[],
  incoming: WalletSeedCandidate[]
): { merged: EditableSeed[]; addedCount: number; updatedCount: number } {
  const byKey = new Map<string, EditableSeed>();
  for (const row of existing) {
    byKey.set(normalizeAssetKey(row.assetId || row.displayName), row);
  }
  let addedCount = 0;
  let updatedCount = 0;
  for (const cand of incoming) {
    const key = normalizeAssetKey(cand.assetId || cand.displayName);
    const prev = byKey.get(key);
    if (!prev) {
      byKey.set(key, {
        id: `${cand.assetId}-${Date.now()}-${addedCount}`,
        assetId: cand.assetId,
        displayName: formatAssetName(cand.assetId, cand.displayName),
        qty: String(cand.detectedQty),
        confidence: cand.confidence,
      });
      addedCount += 1;
    } else {
      const prevQty = Number(prev.qty);
      const replaceFallback = prevQty <= 1 && prev.confidence <= 0.66 && cand.detectedQty > 1;
      const higherConfidence = cand.confidence > prev.confidence + 0.03;
      if (replaceFallback || higherConfidence) {
        byKey.set(key, {
          ...prev,
          qty: String(cand.detectedQty),
          confidence: Math.max(prev.confidence, cand.confidence),
        });
        updatedCount += 1;
      }
    }
  }
  const merged = Array.from(byKey.values()).sort((a, b) =>
    a.displayName.localeCompare(b.displayName)
  );
  return { merged, addedCount, updatedCount };
}

export function StashPickerModal({
  open,
  currencyCatalog,
  initialCandidates,
  initialPagesCaptured,
  onClearInitial,
  onClose,
  onConfirm,
  onNotify,
}: StashPickerModalProps) {
  const [step, setStep] = useState<WizardStep>('intro');
  const [countdown, setCountdown] = useState<number>(3);
  const [scanMode, setScanMode] = useState<'replace' | 'merge'>('replace');
  const [rows, setRows] = useState<EditableSeed[]>([]);
  const [scrollStatus, setScrollStatus] = useState<WalletScrollScanStatus | null>(null);
  const [selectedCurrency, setSelectedCurrency] = useState<CurrencyCatalogItem | null>(null);
  const [newQty, setNewQty] = useState('');
  const [saving, setSaving] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [captureBanner, setCaptureBanner] = useState<{ tone: 'emerald' | 'amber'; text: string } | null>(null);

  useEffect(() => {
    if (!open) {
      setStep('intro');
      setCountdown(3);
      setScanMode('replace');
      setRows([]);
      setScrollStatus(null);
      setSelectedCurrency(null);
      setNewQty('');
      setErrorMsg(null);
      setCaptureBanner(null);
    }
  }, [open]);

  // Populate directly into Review when opened by an in-game F7 Scroll-to-Scan completion
  useEffect(() => {
    if (!open || !initialCandidates) return;
    setRows(toEditableRows(initialCandidates));
    const pages = initialPagesCaptured ?? 1;
    if (initialCandidates.length > 0) {
      setCaptureBanner({
        tone: 'emerald',
        text: `Scroll-to-Scan merged ${pages} page(s) — ${initialCandidates.length} owned currencies detected.`,
      });
    } else {
      setCaptureBanner({
        tone: 'amber',
        text: `Scroll-to-Scan finished (${pages} page(s)), but 0 currencies matched. Make sure PoE 2 is in Windowed Fullscreen with "I Have → Owned" open.`,
      });
    }
    setStep('review');
    onClearInitial?.();
  }, [open, initialCandidates, initialPagesCaptured, onClearInitial]);

  // Listen for live Scroll-to-Scan updates & completion while the modal is open
  useEffect(() => {
    if (!open || !isTauri()) return;
    let cleanup: (() => void) | undefined;
    void subscribeAppEvents({
      onWalletScrollUpdate: (status) => {
        setScrollStatus(status);
        if (status.active || status.phase === 'merging') {
          setStep('scroll-scanning');
        }
      },
      onWalletScrollComplete: (payload) => {
        playCaptureBeep();
        setScrollStatus(null);
        setRows(toEditableRows(payload.candidates));
        if (payload.candidates.length > 0) {
          setCaptureBanner({
            tone: 'emerald',
            text: `Scroll-to-Scan merged ${payload.pagesCaptured} page(s) — ${payload.candidates.length} owned currencies detected.`,
          });
          onNotify(
            `Scroll-to-Scan merged ${payload.pagesCaptured} page(s) (${payload.candidates.length} currencies).`,
            'emerald'
          );
        } else {
          setCaptureBanner({
            tone: 'amber',
            text: `Scroll-to-Scan captured ${payload.pagesCaptured} page(s), but 0 currencies matched.`,
          });
        }
        setStep('review');
      },
    }).then((fn) => {
      cleanup = fn;
    });
    return () => {
      cleanup?.();
    };
  }, [open, onNotify]);

  useEffect(() => {
    if (!open || step !== 'countdown') return;
    if (countdown <= 0) {
      setStep('scanning');
      void runScan(scanMode);
      return;
    }
    const timer = window.setTimeout(() => {
      setCountdown((c) => c - 1);
    }, 1000);
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, step, countdown]);

  async function runScan(mode: 'replace' | 'merge') {
    setErrorMsg(null);
    setCaptureBanner(null);
    try {
      const candidates: WalletSeedCandidate[] = await api.scanIHavePicker();
      playCaptureBeep();
      if (mode === 'merge') {
        const { merged, addedCount, updatedCount } = mergeEditableRows(rows, candidates);
        setRows(merged);
        if (candidates.length > 0) {
          setCaptureBanner({
            tone: 'emerald',
            text: `Page merged — +${addedCount} new, ${updatedCount} updated (${merged.length} total owned currencies).`,
          });
          onNotify(
            `Merged page: +${addedCount} new, ${updatedCount} updated (${merged.length} total).`,
            'emerald'
          );
        } else {
          setCaptureBanner({
            tone: 'amber',
            text: 'Captured page had 0 matched currencies; existing rows preserved.',
          });
        }
      } else {
        setRows(toEditableRows(candidates));
        if (candidates.length > 0) {
          setCaptureBanner({
            tone: 'emerald',
            text: `Screen captured — detected ${candidates.length} owned currencies.`,
          });
          onNotify(`Captured "I Have" picker — ${candidates.length} currencies detected.`, 'emerald');
        } else {
          setCaptureBanner({
            tone: 'amber',
            text: 'Screen captured, but 0 currencies matched. Make sure PoE 2 is in Windowed Fullscreen with the "I Have" → "Owned" tab open, or enter counts manually below.',
          });
          onNotify('Capture completed — 0 currencies matched. Check Windowed Fullscreen & retry.', 'gold');
        }
      }
      setStep('review');
    } catch (err) {
      playCaptureBeep();
      const msg =
        typeof err === 'string'
          ? err
          : err instanceof Error
            ? err.message
            : String(err);
      setErrorMsg(`Scan failed: ${msg}. You can retry or select currencies below.`);
      if (mode === 'replace') {
        setRows([]);
      }
      setStep('review');
    }
  }

  function handleStartCountdown(mode: 'replace' | 'merge' = 'replace') {
    setScanMode(mode);
    setCountdown(3);
    setErrorMsg(null);
    setStep('countdown');
  }

  async function handleStartScrollScan() {
    setErrorMsg(null);
    setCaptureBanner(null);
    try {
      const st = await api.startWalletScrollScan();
      setScrollStatus(st);
      setStep('scroll-scanning');
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setErrorMsg(msg);
      onNotify(msg, 'rose');
    }
  }

  async function handleStopScrollScan() {
    try {
      const st = await api.stopWalletScrollScan();
      setScrollStatus(st);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setErrorMsg(msg);
    }
  }

  function handleAddCustomRow() {
    if (!selectedCurrency) {
      onNotify('Select a currency from the dropdown.', 'rose');
      return;
    }
    const cleanName = selectedCurrency.displayName;
    const parsedQty = Number(newQty);
    if (!Number.isFinite(parsedQty) || parsedQty < 0) {
      onNotify('Enter a valid non-negative quantity.', 'rose');
      return;
    }
    const assetId = selectedCurrency.assetId || normalizeAssetKey(cleanName);
    setRows((prev) => [
      ...prev,
      {
        id: `${assetId}-${Date.now()}`,
        assetId,
        displayName: cleanName,
        qty: String(parsedQty),
        confidence: 1.0,
      },
    ]);
    setSelectedCurrency(null);
    setNewQty('');
  }

  async function handleConfirmSeed() {
    const validSeeds = rows
      .map((r) => ({
        assetId: r.assetId,
        displayName: r.displayName,
        freeQty: Number(r.qty),
      }))
      .filter((s) => s.assetId && Number.isFinite(s.freeQty) && s.freeQty >= 0);

    if (validSeeds.length === 0) {
      onNotify('Add at least one currency with a valid quantity.', 'rose');
      return;
    }

    setSaving(true);
    try {
      const updated = await api.seedWalletBalances(validSeeds);
      onConfirm(updated);
      onNotify(`Starting wallet seeded with ${validSeeds.length} currencies.`, 'emerald');
      onClose();
    } catch (err) {
      const msg =
        typeof err === 'string'
          ? err
          : err instanceof Error
            ? err.message
            : 'Failed to save starting wallet';
      onNotify(msg, 'rose');
    } finally {
      setSaving(false);
    }
  }

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-xs">
      <div className="w-full max-w-2xl rounded-[14px] border border-[#27272a] bg-[#111113] shadow-[0_24px_64px_rgba(0,0,0,0.75)]">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-[#1e1e22] px-5 py-4">
          <div className="flex items-center gap-2.5">
            <div className="grid h-8 w-8 place-items-center rounded-[8px] border border-[#d4af37]/35 bg-[#d4af37]/12 text-[#e5c354]">
              <Camera className="h-4 w-4" />
            </div>
            <div>
              <h2 className="text-[14px] font-semibold text-[#fafafa]">
                Scan &ldquo;I Have&rdquo; Stash Picker
              </h2>
              <p className="text-[11.5px] text-[#71717a]">
                Auto-seed your multi-asset starting wallet directly from PoE 2&apos;s Currency Exchange picker
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-md p-1 text-[#71717a] hover:bg-[#1a1a1f] hover:text-[#fafafa] cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        <div className="p-5">
          {step === 'intro' && (
            <div className="flex flex-col gap-4">
              <div className="rounded-[10px] border border-[#27272a] bg-[#0c0c0e] p-4 text-[12.5px] text-[#a1a1aa]">
                <ol className="list-decimal space-y-2 pl-4">
                  <li>
                    In Path of Exile 2, open Alva / Ange&apos;s <strong className="text-[#fafafa]">Currency Exchange</strong>.
                  </li>
                  <li>
                    Click the <strong className="text-[#e5c354]">I Have</strong> slot, then click the <strong className="text-[#fafafa]">Owned</strong> tab on the left so your owned currency cards are visible.
                  </li>
                  <li>
                    For a multi-page stash, click <strong className="text-[#e5c354]">Scroll-to-Scan (F7)</strong> (or press <strong className="text-[#e5c354]">F7</strong> directly in-game), scroll down manually pausing ~0.3s per page, then press <strong className="text-[#e5c354]">F7</strong> again to merge all pages.
                  </li>
                  <li>
                    Review or edit any extracted stack counts before confirming your starting wallet.
                  </li>
                </ol>
              </div>
              <div className="flex flex-wrap items-center justify-end gap-2">
                <Button variant="ghost" onClick={onClose}>
                  Cancel
                </Button>
                <Button variant="default" onClick={() => handleStartCountdown('replace')}>
                  <Camera className="h-3.5 w-3.5" />
                  Single Page (3s)
                </Button>
                {isTauri() && (
                  <Button variant="gold" onClick={() => void handleStartScrollScan()}>
                    <Layers className="h-3.5 w-3.5" />
                    Scroll-to-Scan (F7)
                  </Button>
                )}
              </div>
            </div>
          )}

          {step === 'countdown' && (
            <div className="flex flex-col items-center justify-center gap-4 py-10 text-center">
              <div className="mono grid h-20 w-20 place-items-center rounded-full border-2 border-[#d4af37] bg-[#d4af37]/12 text-3xl font-bold text-[#e5c354] shadow-[0_0_30px_rgba(212,175,55,0.2)]">
                {countdown}
              </div>
              <div>
                <p className="text-[14px] font-semibold text-[#fafafa]">
                  Switch to PoE 2 with &ldquo;I Have&rdquo; picker open...
                </p>
                <p className="mt-1 text-[12px] text-[#71717a]">
                  Capturing currency icons &amp; stack numbers automatically in {countdown}s
                </p>
              </div>
              <Button variant="ghost" size="sm" onClick={() => setStep('intro')}>
                Cancel Countdown
              </Button>
            </div>
          )}

          {step === 'scanning' && (
            <div className="flex flex-col items-center justify-center gap-3 py-10 text-center">
              <RefreshCw className="h-7 w-7 animate-spin text-[#d4af37]" />
              <p className="text-[13px] font-medium text-[#fafafa]">
                Hashing currency icons &amp; reading stack counts...
              </p>
            </div>
          )}

          {step === 'scroll-scanning' && (
            <div className="flex flex-col items-center justify-center gap-4 py-8 text-center">
              <div className="flex h-16 w-16 items-center justify-center rounded-full border-2 border-[#d4af37] bg-[#d4af37]/12 text-[#e5c354] shadow-[0_0_28px_rgba(212,175,55,0.22)]">
                <Layers className="h-7 w-7 animate-pulse" />
              </div>
              <div>
                <p className="text-[14px] font-semibold text-[#fafafa]">
                  {scrollStatus?.phase === 'merging'
                    ? 'Finishing OCR & merging captured pages...'
                    : 'Scroll-to-Scan active — scroll through "I Have" in PoE 2'}
                </p>
                <p className="mt-1.5 text-[12px] text-[#a1a1aa]">
                  Pages captured:{' '}
                  <strong className="mono text-[#34d399]">
                    {scrollStatus?.pagesCaptured ?? 0}
                  </strong>{' '}
                  &middot; OCR done:{' '}
                  <strong className="mono text-[#fafafa]">
                    {scrollStatus?.pagesProcessed ?? 0}
                  </strong>{' '}
                  &middot; Unique currencies:{' '}
                  <strong className="mono text-[#e5c354]">
                    {scrollStatus?.itemsFound ?? 0}
                  </strong>
                </p>
                <p className="mt-1 text-[11.5px] text-[#71717a]">
                  Pause ~0.3s after each scroll step; press <strong className="text-[#e5c354]">F7</strong> in-game or click below when done.
                </p>
              </div>
              <Button
                variant="gold"
                disabled={scrollStatus?.phase === 'merging'}
                onClick={() => void handleStopScrollScan()}
              >
                <Square className="h-3.5 w-3.5" />
                {scrollStatus?.phase === 'merging' ? 'Merging...' : 'Finish & Merge (F7)'}
              </Button>
            </div>
          )}

          {step === 'review' && (
            <div className="flex flex-col gap-4">
              {captureBanner && (
                <div
                  className={`rounded-[9px] border px-3.5 py-2.5 text-[12px] ${
                    captureBanner.tone === 'emerald'
                      ? 'border-[#10b981]/35 bg-[#10b981]/10 text-[#6ee7b7]'
                      : 'border-[#f59e0b]/35 bg-[#f59e0b]/10 text-[#fbbf24]'
                  }`}
                >
                  {captureBanner.text}
                </div>
              )}
              {errorMsg && (
                <div className="rounded-[9px] border border-[#f59e0b]/30 bg-[#f59e0b]/10 px-3.5 py-2.5 text-[12px] text-[#fbbf24]">
                  {errorMsg}
                </div>
              )}

              <div className="flex items-center justify-between">
                <div className="flex items-center gap-2">
                  <Badge variant="gold">{rows.length} Currencies Detected</Badge>
                  <span className="text-[11.5px] text-[#71717a]">
                    Edit any stack count before confirming
                  </span>
                </div>
                <div className="flex items-center gap-1.5">
                  <Button
                    variant="default"
                    size="sm"
                    onClick={() => handleStartCountdown('merge')}
                    title="Capture another scrolled page and merge into this list"
                  >
                    <Plus className="h-3 w-3" />
                    Add Page (3s)
                  </Button>
                  <Button
                    variant="default"
                    size="sm"
                    onClick={() => handleStartCountdown('replace')}
                  >
                    <RefreshCw className="h-3 w-3" />
                    Rescan (3s)
                  </Button>
                </div>
              </div>

              <div className="max-h-72 overflow-y-auto rounded-[10px] border border-[#27272a] bg-[#0c0c0e]">
                <table className="w-full border-collapse text-left">
                  <thead>
                    <tr className="border-b border-[#27272a] bg-white/[0.02] text-[10.5px] font-semibold uppercase tracking-wider text-[#71717a]">
                      <th className="px-3 py-2">Currency</th>
                      <th className="px-3 py-2">Match</th>
                      <th className="px-3 py-2 w-36">Starting Qty</th>
                      <th className="px-3 py-2 w-10 text-right"></th>
                    </tr>
                  </thead>
                  <tbody>
                    {rows.map((row) => (
                      <tr
                        key={row.id}
                        className="border-b border-[#1e1e22] last:border-none"
                      >
                        <td className="px-3 py-2">
                          <div className="flex items-center gap-2.5">
                            <CurrencyIcon
                              assetId={row.assetId}
                              displayName={row.displayName}
                              size="sm"
                            />
                            <span className="text-[12.5px] font-medium text-[#fafafa]">
                              {row.displayName}
                            </span>
                          </div>
                        </td>
                        <td className="px-3 py-2">
                          <Badge
                            variant={row.confidence >= 0.9 ? 'emerald' : 'amber'}
                          >
                            {Math.round(row.confidence * 100)}%
                          </Badge>
                        </td>
                        <td className="px-3 py-2">
                          <Input
                            mono
                            type="number"
                            min={0}
                            step="any"
                            value={row.qty}
                            onChange={(e) => {
                              const val = e.target.value;
                              setRows((prev) =>
                                prev.map((item) =>
                                  item.id === row.id ? { ...item, qty: val } : item
                                )
                              );
                            }}
                          />
                        </td>
                        <td className="px-3 py-2 text-right">
                          <button
                            type="button"
                            onClick={() =>
                              setRows((prev) => prev.filter((item) => item.id !== row.id))
                            }
                            className="rounded p-1 text-[#71717a] hover:bg-[#1a1a1f] hover:text-[#fb7185] cursor-pointer"
                            title="Remove row"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              {/* Add currency from catalog */}
              <div className="flex items-center gap-2 rounded-[9px] border border-[#1e1e22] bg-[#141417] p-2.5">
                <CurrencyCombobox
                  catalog={currencyCatalog}
                  value={selectedCurrency}
                  onChange={setSelectedCurrency}
                  placeholder="Select PoE 2 currency..."
                  className="flex-1"
                />
                <Input
                  mono
                  type="number"
                  min={0}
                  step="any"
                  placeholder="Qty"
                  value={newQty}
                  onChange={(e) => setNewQty(e.target.value)}
                  className="w-28"
                />
                <Button size="sm" onClick={handleAddCustomRow}>
                  <Plus className="h-3.5 w-3.5" />
                  Add
                </Button>
              </div>

              <div className="flex items-center justify-end gap-2 pt-1">
                <Button variant="ghost" onClick={onClose}>
                  Cancel
                </Button>
                <Button
                  variant="gold"
                  disabled={saving || rows.length === 0}
                  onClick={() => void handleConfirmSeed()}
                >
                  <Check className="h-3.5 w-3.5" />
                  {saving ? 'Saving...' : 'Confirm Starting Wallet'}
                </Button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
