import { useEffect, useMemo, useState } from 'react';
import {
  Camera,
  Check,
  Edit3,
  PauseCircle,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Square,
  Trash2,
  X,
} from 'lucide-react';
import {
  Badge,
  Button,
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
  Input,
  Switch,
  Tabs,
} from '@/components/ui';
import { CurrencyCombobox } from '@/components/CurrencyCombobox';
import { CurrencyIcon } from '@/components/CurrencyIcon';
import { StashPickerModal } from '@/components/StashPickerModal';
import { api } from '@/lib/api';
import {
  formatAssetName,
  formatInt,
  formatNumber,
  formatSigned,
  formatTimeShort,
  normalizeAssetKey,
} from '@/lib/format';
import type {
  AssetBalance,
  CurrencyCatalogItem,
  ObservedSlot,
  WalletSeedCandidate,
  WalletSummary,
} from '@/types';

export interface ExchangeLedgerPageProps {
  slots: ObservedSlot[];
  altTooltipActive: boolean;
  wallet: WalletSummary;
  currencyCatalog: CurrencyCatalogItem[];
  sessionActive: boolean;
  exchangeAutoWake: boolean;
  externalWalletScan?: { candidates: WalletSeedCandidate[]; pagesCaptured: number } | null;
  onClearExternalWalletScan?: () => void;
  onScanSlots: () => Promise<void>;
  onToggleSession: (active: boolean) => Promise<void>;
  onToggleAutoWake: (enabled: boolean) => Promise<boolean>;
  onWalletUpdated: (wallet: WalletSummary) => void;
  onNotify: (msg: string, tone?: 'gold' | 'emerald' | 'rose' | 'zinc') => void;
}

type ExchangeTab = 'slots' | 'wallet' | 'journal';

function statusBadgeVariant(status: ObservedSlot['status']) {
  switch (status) {
    case 'Completed':
      return 'emerald' as const;
    case 'Listed':
      return 'gold' as const;
    case 'Cancelled':
      return 'rose' as const;
    default:
      return 'zinc' as const;
  }
}

function statusLabel(status: ObservedSlot['status']): string {
  switch (status) {
    case 'Completed':
      return 'ORDER COMPLETED';
    case 'Listed':
      return 'ORDER LISTED';
    case 'Cancelled':
      return 'ORDER CANCELLED';
    default:
      return 'EMPTY';
  }
}

export function ExchangeLedgerPage({
  slots,
  altTooltipActive,
  wallet,
  currencyCatalog,
  sessionActive,
  exchangeAutoWake,
  externalWalletScan,
  onClearExternalWalletScan,
  onScanSlots,
  onToggleSession,
  onToggleAutoWake,
  onWalletUpdated,
  onNotify,
}: ExchangeLedgerPageProps) {
  const [activeTab, setActiveTab] = useState<ExchangeTab>('slots');
  const [scanning, setScanning] = useState(false);
  const [togglingSession, setTogglingSession] = useState(false);
  const [savingAutoWake, setSavingAutoWake] = useState(false);
  const [pickerOpen, setPickerOpen] = useState(false);

  useEffect(() => {
    if (externalWalletScan) {
      setActiveTab('wallet');
      setPickerOpen(true);
    }
  }, [externalWalletScan]);

  // Inline wallet edit state
  const [editingAssetId, setEditingAssetId] = useState<string | null>(null);
  const [editFree, setEditFree] = useState('');
  const [editLocked, setEditLocked] = useState('');
  const [editAvgCost, setEditAvgCost] = useState('');
  const [savingEdit, setSavingEdit] = useState(false);

  // Quick add arbitrary currency
  const [addingAsset, setAddingAsset] = useState(false);
  const [selectedCatalogItem, setSelectedCatalogItem] = useState<CurrencyCatalogItem | null>(null);
  const [newAssetQty, setNewAssetQty] = useState('');
  const [newAssetCost, setNewAssetCost] = useState('');

  const iconByAsset = useMemo(() => {
    const map = new Map<string, string>();
    for (const item of currencyCatalog) {
      if (item.iconUrl) {
        map.set(normalizeAssetKey(item.assetId), item.iconUrl);
        map.set(normalizeAssetKey(item.displayName), item.iconUrl);
      }
    }
    return map;
  }, [currencyCatalog]);

  const normalizedSlots = useMemo(() => {
    const out: ObservedSlot[] = [];
    for (let i = 0; i < 10; i++) {
      const found = slots.find((s) => s.slotIndex === i) ?? slots[i];
      if (found) {
        out.push(found);
      } else {
        out.push({
          slotIndex: i,
          status: 'Empty',
          wantAsset: '',
          haveAsset: '',
          wantIconHash: '',
          haveIconHash: '',
          buyingDesaturated: false,
          sellingDesaturated: false,
          wantTotal: 0,
          haveTotal: 0,
          receivedQty: 0,
          leftoverQty: 0,
          rawOcr: '',
        });
      }
    }
    return out;
  }, [slots]);

  const slotCounts = useMemo(() => {
    let active = 0;
    let completed = 0;
    let listed = 0;
    let cancelled = 0;
    for (const s of normalizedSlots) {
      if (s.status !== 'Empty') active++;
      if (s.status === 'Completed') completed++;
      if (s.status === 'Listed') listed++;
      if (s.status === 'Cancelled') cancelled++;
    }
    return { active, completed, listed, cancelled };
  }, [normalizedSlots]);

  const lockedValueEx = useMemo(
    () =>
      wallet.balances.reduce(
        (sum, b) => sum + b.lockedQty * (b.markPriceEx ?? b.avgCostEx ?? 0),
        0
      ),
    [wallet.balances]
  );

  async function handleScanClick() {
    setScanning(true);
    try {
      await onScanSlots();
    } finally {
      setScanning(false);
    }
  }

  function startInlineEdit(row: AssetBalance) {
    setEditingAssetId(row.assetId);
    setEditFree(String(row.freeQty));
    setEditLocked(String(row.lockedQty));
    setEditAvgCost(String(row.avgCostEx));
  }

  async function saveInlineEdit(row: AssetBalance) {
    const freeQty = Number(editFree);
    const lockedQty = Number(editLocked);
    const avgCostEx = Number(editAvgCost);
    if (
      !Number.isFinite(freeQty) ||
      !Number.isFinite(lockedQty) ||
      !Number.isFinite(avgCostEx) ||
      freeQty < 0 ||
      lockedQty < 0 ||
      avgCostEx < 0
    ) {
      onNotify('Enter valid non-negative numbers.', 'rose');
      return;
    }

    setSavingEdit(true);
    try {
      const updated = await api.updateWalletBalance({
        assetId: row.assetId,
        displayName: row.displayName,
        freeQty,
        lockedQty,
        avgCostEx,
      });
      onWalletUpdated(updated);
      setEditingAssetId(null);
      onNotify(`Updated ${row.displayName} balance.`, 'emerald');
    } catch (err) {
      // Optimistic local update if backend is offline preview
      const nextBalances = wallet.balances.map((b) =>
        b.assetId === row.assetId
          ? {
              ...b,
              freeQty,
              lockedQty,
              avgCostEx,
              totalCostEx: (freeQty + lockedQty) * avgCostEx,
            }
          : b
      );
      onWalletUpdated({ ...wallet, balances: nextBalances });
      setEditingAssetId(null);
      const msg = err instanceof Error ? err.message : 'Updated locally';
      onNotify(`Saved locally (${msg})`, 'gold');
    } finally {
      setSavingEdit(false);
    }
  }

  async function handleAddNewAsset() {
    if (!selectedCatalogItem) {
      onNotify('Select a currency from the dropdown.', 'rose');
      return;
    }
    const clean = selectedCatalogItem.displayName;
    const freeQty = Number(newAssetQty);
    const avgCostEx = Number(newAssetCost || String(selectedCatalogItem.priceEx || 0));
    if (!Number.isFinite(freeQty) || freeQty < 0) {
      onNotify('Provide a valid starting quantity.', 'rose');
      return;
    }
    const assetId = selectedCatalogItem.assetId || normalizeAssetKey(clean);
    try {
      const updated = await api.updateWalletBalance({
        assetId,
        displayName: clean,
        freeQty,
        lockedQty: 0,
        avgCostEx: Number.isFinite(avgCostEx) ? avgCostEx : 0,
      });
      onWalletUpdated(updated);
      onNotify(`Added ${clean} to multi-asset wallet.`, 'emerald');
    } catch {
      const next: AssetBalance = {
        assetId,
        displayName: clean,
        freeQty,
        lockedQty: 0,
        avgCostEx: Number.isFinite(avgCostEx) ? avgCostEx : 0,
        totalCostEx: freeQty * (Number.isFinite(avgCostEx) ? avgCostEx : 0),
        markPriceEx: Number.isFinite(avgCostEx) ? avgCostEx : 0,
        realizedPnlEx: 0,
      };
      onWalletUpdated({
        ...wallet,
        balances: [...wallet.balances, next],
      });
      onNotify(`Added ${clean} locally.`, 'gold');
    }
    setAddingAsset(false);
    setSelectedCatalogItem(null);
    setNewAssetQty('');
    setNewAssetCost('');
  }

  async function handleDeleteAsset(row: AssetBalance) {
    try {
      const updated = await api.deleteWalletBalance(row.assetId);
      if (editingAssetId === row.assetId) {
        setEditingAssetId(null);
      }
      onWalletUpdated(updated);
      onNotify(`Removed ${row.displayName} from wallet.`, 'emerald');
    } catch (err) {
      const nextBalances = wallet.balances.filter((b) => b.assetId !== row.assetId);
      onWalletUpdated({ ...wallet, balances: nextBalances });
      const msg = err instanceof Error ? err.message : 'Removed locally';
      onNotify(`Removed locally (${msg})`, 'gold');
    }
  }

  async function handleResetAll() {
    if (!window.confirm('Reset all wallet balances, active slots, and trade journal?')) {
      return;
    }
    try {
      const updated = await api.resetLedgerAll();
      setEditingAssetId(null);
      onWalletUpdated(updated);
      onNotify('Wallet, active slots, and trade journal reset.', 'emerald');
    } catch (err) {
      onWalletUpdated({
        totalNetWorthEx: 0,
        totalNetWorthDiv: 0,
        realizedPnlEx: 0,
        balances: [],
        journal: [],
      });
      const msg = err instanceof Error ? err.message : 'Reset locally';
      onNotify(`Reset locally (${msg})`, 'gold');
    }
  }

  return (
    <div className="flex flex-col gap-[18px]">
      {/* 4-KPI Summary Strip */}
      <div className="grid grid-cols-2 gap-3.5 lg:grid-cols-4">
        <div className="rounded-[10px] border border-[#27272a] bg-[#111113] px-4 py-3.5">
          <div className="flex items-center justify-between text-[11.5px] text-[#71717a]">
            <span>Active Exchange Slots</span>
            <Badge variant="gold">{slotCounts.active}/10</Badge>
          </div>
          <div className="mono mt-1 text-[20px] font-semibold tracking-[-0.02em] text-[#fafafa]">
            {slotCounts.active} / 10
          </div>
          <div className="mt-0.5 text-[11.5px] text-[#a1a1aa]">
            {slotCounts.completed} Completed &middot; {slotCounts.listed} Listed &middot;{' '}
            {slotCounts.cancelled} Cancelled
          </div>
        </div>

        <div className="rounded-[10px] border border-[#27272a] bg-[#111113] px-4 py-3.5">
          <div className="flex items-center justify-between text-[11.5px] text-[#71717a]">
            <span>Multi-Asset Net Worth</span>
            <Badge variant="zinc">{wallet.balances.length} Assets</Badge>
          </div>
          <div className="mono mt-1 text-[20px] font-semibold tracking-[-0.02em] text-[#e5c354]">
            {formatInt(wallet.totalNetWorthEx)} ex
          </div>
          <div className="mono mt-0.5 text-[11.5px] text-[#a1a1aa]">
            ~{formatNumber(wallet.totalNetWorthDiv, 2)} Divine equiv.
          </div>
        </div>

        <div className="rounded-[10px] border border-[#27272a] bg-[#111113] px-4 py-3.5">
          <div className="flex items-center justify-between text-[11.5px] text-[#71717a]">
            <span>Realized P&amp;L</span>
            <Badge variant={wallet.realizedPnlEx >= 0 ? 'emerald' : 'rose'}>
              {wallet.realizedPnlEx >= 0 ? 'PROFIT' : 'LOSS'}
            </Badge>
          </div>
          <div
            className={`mono mt-1 text-[20px] font-semibold tracking-[-0.02em] ${
              wallet.realizedPnlEx >= 0 ? 'text-[#34d399]' : 'text-[#fb7185]'
            }`}
          >
            {formatSigned(wallet.realizedPnlEx, ' ex', 1)}
          </div>
          <div className="mt-0.5 text-[11.5px] text-[#a1a1aa]">
            {wallet.journal.length} double-entry trades logged
          </div>
        </div>

        <div className="rounded-[10px] border border-[#27272a] bg-[#111113] px-4 py-3.5">
          <div className="flex items-center justify-between text-[11.5px] text-[#71717a]">
            <span>Capital Locked in Slots</span>
            <Badge variant="zinc">Escrow</Badge>
          </div>
          <div className="mono mt-1 text-[20px] font-semibold tracking-[-0.02em] text-[#fafafa]">
            {formatInt(lockedValueEx)} ex
          </div>
          <div className="mt-0.5 text-[11.5px] text-[#a1a1aa]">
            Tracked via perceptual icon-hash
          </div>
        </div>
      </div>

      {/* Internal Tabs */}
      <Tabs<ExchangeTab>
        value={activeTab}
        onChange={setActiveTab}
        tabs={[
          { id: 'slots', label: `Active Slots (${slotCounts.active}/10)` },
          { id: 'wallet', label: 'Multi-Asset Wallet', count: wallet.balances.length },
          { id: 'journal', label: 'Trade Journal', count: wallet.journal.length },
        ]}
      />

      {/* Tab 2.1: Active Slots (10/10) */}
      {activeTab === 'slots' && (
        <div className="flex flex-col gap-4">
          <Switch
            checked={exchangeAutoWake}
            disabled={savingAutoWake}
            label="Auto-wake Currency Exchange"
            description="Scans the order board when it opens or changes in the focused game. A manually started trading session takes priority."
            onCheckedChange={(enabled) => {
              setSavingAutoWake(true);
              void onToggleAutoWake(enabled).finally(() => setSavingAutoWake(false));
            }}
          />

          {altTooltipActive && (
            <div className="flex items-center justify-between gap-3 rounded-[9px] border border-[#f59e0b]/35 bg-[#f59e0b]/11 px-3.5 py-2.5 text-[12px] text-[#fbbf24]">
              <div className="flex items-center gap-2">
                <PauseCircle className="h-4 w-4 shrink-0" />
                <span>
                  <strong>Alt-Tooltip Overlap Detected — Slot Diffing Paused.</strong> Market
                  Ratio tooltip is covering Slots 1&ndash;6; zero phantom clears will be posted.
                </span>
              </div>
              <Badge variant="amber">ALT PAUSED</Badge>
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[9px] border border-[#27272a] bg-[#141417] px-3.5 py-2.5">
            <div className="flex flex-wrap items-center gap-2.5">
              <Badge variant="gold">2&times;5 EXCHANGE BOARD</Badge>
              <span className="text-[12px] text-[#a1a1aa]">
                Multiset order diffing handles PoE 2 slot compaction and 2-step partial claims without double-counting.
              </span>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Button
                variant={sessionActive ? 'danger' : 'gold'}
                size="sm"
                disabled={togglingSession}
                onClick={() => {
                  setTogglingSession(true);
                  void onToggleSession(!sessionActive).finally(() => setTogglingSession(false));
                }}
              >
                {sessionActive ? (
                  <>
                    <Square className="h-3.5 w-3.5" />
                    Stop Session
                  </>
                ) : (
                  <>
                    <Play className="h-3.5 w-3.5" />
                    Start Trading Session
                  </>
                )}
              </Button>
              <Button variant="default" size="sm" disabled={scanning} onClick={() => void handleScanClick()}>
                <RefreshCw className={`h-3.5 w-3.5 ${scanning ? 'animate-spin' : ''}`} />
                {scanning ? 'Scanning...' : 'Scan Slots Now'}
              </Button>
              <Button variant="danger" size="sm" onClick={() => void handleResetAll()}>
                <RotateCcw className="h-3.5 w-3.5" />
                Reset All
              </Button>
            </div>
          </div>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-5">
            {normalizedSlots.map((slot) => {
              const isEmpty = slot.status === 'Empty';
              const isHighlight = slot.status === 'Completed';
              const wantName = formatAssetName(slot.wantAsset, slot.wantName);
              const haveName = formatAssetName(slot.haveAsset, slot.haveName);

              if (isEmpty) {
                return (
                  <div
                    key={slot.slotIndex}
                    className="flex min-h-[164px] flex-col items-center justify-center rounded-[10px] border border-dashed border-[#27272a] bg-[#111113]/45 p-3 text-center text-[#71717a]"
                  >
                    <span className="mono text-[10.5px] font-semibold">
                      SLOT #{slot.slotIndex + 1}
                    </span>
                    <span className="mt-1 text-[12px]">Empty Order Slot</span>
                  </div>
                );
              }

              const isPartialCompleted =
                slot.status === 'Completed' &&
                ((slot.receivedQty > 0 && slot.leftoverQty > 0) ||
                  (slot.buyingDesaturated && slot.leftoverQty > 0));

              return (
                <div
                  key={slot.slotIndex}
                  className={`flex min-h-[164px] flex-col gap-2.5 rounded-[10px] border p-3 transition-colors ${
                    isHighlight
                      ? 'border-[#d4af37]/35 bg-[#141417] shadow-[0_0_0_1px_rgba(212,175,55,0.10),inset_0_1px_0_rgba(212,175,55,0.14)]'
                      : 'border-[#27272a] bg-[#141417] hover:border-[#3f3f46]'
                  }`}
                >
                  <div className="flex items-center justify-between gap-1.5">
                    <span className="mono text-[10.5px] font-semibold text-[#71717a]">
                      SLOT #{slot.slotIndex + 1}
                    </span>
                    <Badge variant={statusBadgeVariant(slot.status)}>
                      {isPartialCompleted ? 'PARTIAL CLAIM' : statusLabel(slot.status)}
                    </Badge>
                  </div>

                  {/* Buying (Receive) Row */}
                  <div className="flex items-center justify-between rounded-[7px] border border-[#1e1e22] bg-[#0c0c0e] px-2 py-1.5 text-[11.5px]">
                    <div className="flex min-w-0 items-center gap-2">
                      <CurrencyIcon
                        assetId={slot.wantAsset}
                        displayName={wantName}
                        iconUrl={iconByAsset.get(normalizeAssetKey(slot.wantAsset)) ?? iconByAsset.get(normalizeAssetKey(wantName))}
                        size="sm"
                        desaturated={slot.buyingDesaturated}
                      />
                      <div className="min-w-0">
                        <div className="text-[10px] uppercase text-[#71717a]">Buying</div>
                        <div className="truncate text-[11.5px] font-medium text-[#fafafa]">
                          {wantName}
                        </div>
                      </div>
                    </div>
                    <div className="mono text-right">
                      <div
                        className={`font-semibold ${
                          slot.buyingDesaturated ? 'text-[#71717a]' : 'text-[#34d399]'
                        }`}
                      >
                        {formatInt(slot.receivedQty)}
                      </div>
                      <div className="text-[10px] text-[#71717a]">
                        / {formatInt(slot.wantTotal)}
                      </div>
                    </div>
                  </div>

                  {/* Selling (Leftover/Escrow) Row */}
                  <div className="flex items-center justify-between rounded-[7px] border border-[#1e1e22] bg-[#0c0c0e] px-2 py-1.5 text-[11.5px]">
                    <div className="flex min-w-0 items-center gap-2">
                      <CurrencyIcon
                        assetId={slot.haveAsset}
                        displayName={haveName}
                        iconUrl={iconByAsset.get(normalizeAssetKey(slot.haveAsset)) ?? iconByAsset.get(normalizeAssetKey(haveName))}
                        size="sm"
                        desaturated={slot.sellingDesaturated}
                      />
                      <div className="min-w-0">
                        <div className="text-[10px] uppercase text-[#71717a]">Selling</div>
                        <div className="truncate text-[11.5px] font-medium text-[#fafafa]">
                          {haveName}
                        </div>
                      </div>
                    </div>
                    <div className="mono text-right">
                      <div
                        className={`font-semibold ${
                          slot.sellingDesaturated ? 'text-[#71717a]' : 'text-[#e5c354]'
                        }`}
                      >
                        {formatInt(slot.leftoverQty)}
                      </div>
                      <div className="text-[10px] text-[#71717a]">
                        / {formatInt(slot.haveTotal)}
                      </div>
                    </div>
                  </div>

                  {/* Icon Hash Footer */}
                  <div className="mono mt-auto flex items-center justify-between border-t border-[#1e1e22] pt-1.5 text-[10px] text-[#71717a]">
                    <span>
                      {slot.wantIconHash?.slice(0, 6) || '#----'} /{' '}
                      {slot.haveIconHash?.slice(0, 6) || '#----'}
                    </span>
                    <span>
                      {slot.buyingDesaturated
                        ? '0-Buy'
                        : slot.sellingDesaturated
                          ? '0-Sell'
                          : 'Active'}
                    </span>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* Tab 2.2: Multi-Asset Wallet */}
      {activeTab === 'wallet' && (
        <Card>
          <CardHeader className="flex-wrap">
            <div>
              <CardTitle>Multi-Asset Currency Wallet</CardTitle>
              <CardDescription>
                Tracks arbitrary PoE 2 currencies (splinters, omens, annulments, orbs) with Free vs Locked escrow and moving average cost basis.
              </CardDescription>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Button size="sm" onClick={() => setAddingAsset((v) => !v)}>
                <Plus className="h-3.5 w-3.5" />
                Add Currency
              </Button>
              <Button variant="gold" size="sm" onClick={() => setPickerOpen(true)}>
                <Camera className="h-3.5 w-3.5" />
                Scan &ldquo;I Have&rdquo; Stash Picker
              </Button>
              <Button variant="danger" size="sm" onClick={() => void handleResetAll()}>
                <RotateCcw className="h-3.5 w-3.5" />
                Reset All
              </Button>
            </div>
          </CardHeader>

          {addingAsset && (
            <CardContent className="border-b border-[#1e1e22] bg-[#0c0c0e] py-3">
              <div className="flex flex-wrap items-center gap-2">
                <CurrencyCombobox
                  catalog={currencyCatalog}
                  value={selectedCatalogItem}
                  onChange={(item) => {
                    setSelectedCatalogItem(item);
                    if (item.priceEx > 0) {
                      setNewAssetCost(String(item.priceEx));
                    }
                  }}
                  placeholder="Search PoE 2 currency..."
                  className="min-w-[260px] flex-1"
                />
                <Input
                  mono
                  type="number"
                  min={0}
                  step="any"
                  placeholder="Free Qty"
                  value={newAssetQty}
                  onChange={(e) => setNewAssetQty(e.target.value)}
                  className="w-28"
                />
                <Input
                  mono
                  type="number"
                  min={0}
                  step="any"
                  placeholder="Avg Cost (ex)"
                  value={newAssetCost}
                  onChange={(e) => setNewAssetCost(e.target.value)}
                  className="w-32"
                />
                <Button variant="gold" size="sm" onClick={() => void handleAddNewAsset()}>
                  <Check className="h-3.5 w-3.5" />
                  Save
                </Button>
                <Button variant="ghost" size="sm" onClick={() => setAddingAsset(false)}>
                  Cancel
                </Button>
              </div>
            </CardContent>
          )}

          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-left">
              <thead>
                <tr className="border-b border-[#27272a] bg-white/[0.015] text-[11px] font-semibold uppercase tracking-wider text-[#71717a]">
                  <th className="px-4 py-2.5">Currency Asset</th>
                  <th className="px-4 py-2.5">Free</th>
                  <th className="px-4 py-2.5">Locked (Slots)</th>
                  <th className="px-4 py-2.5">Total Held</th>
                  <th className="px-4 py-2.5">Held Avg Cost</th>
                  <th className="px-4 py-2.5">Est. Value</th>
                  <th className="px-4 py-2.5">Realized P&amp;L</th>
                  <th className="px-4 py-2.5 text-right">Edit</th>
                </tr>
              </thead>
              <tbody>
                {wallet.balances.map((row) => {
                  const isEditing = editingAssetId === row.assetId;
                  const totalHeld = row.freeQty + row.lockedQty;
                  const mark = row.markPriceEx ?? row.avgCostEx;
                  const estVal = totalHeld * mark;
                  const pnl = row.realizedPnlEx ?? 0;

                  return (
                    <tr
                      key={row.assetId}
                      className="border-b border-[#1e1e22] text-[12.5px] last:border-none hover:bg-white/[0.02]"
                    >
                      <td className="px-4 py-2.5">
                        <div className="flex items-center gap-2.5">
                          <CurrencyIcon
                            assetId={row.assetId}
                            displayName={row.displayName}
                            size="sm"
                          />
                          <div>
                            <div className="font-medium text-[#fafafa]">
                              {formatAssetName(row.assetId, row.displayName)}
                            </div>
                            {row.iconHash && (
                              <div className="mono text-[10.5px] text-[#71717a]">
                                {row.iconHash}
                              </div>
                            )}
                          </div>
                        </div>
                      </td>

                      <td className="mono px-4 py-2.5 text-[#fafafa]">
                        {isEditing ? (
                          <Input
                            mono
                            type="number"
                            min={0}
                            step="any"
                            value={editFree}
                            onChange={(e) => setEditFree(e.target.value)}
                            className="w-24"
                          />
                        ) : (
                          formatNumber(row.freeQty, 2)
                        )}
                      </td>

                      <td className="mono px-4 py-2.5 text-[#a1a1aa]">
                        {isEditing ? (
                          <Input
                            mono
                            type="number"
                            min={0}
                            step="any"
                            value={editLocked}
                            onChange={(e) => setEditLocked(e.target.value)}
                            className="w-24"
                          />
                        ) : (
                          formatNumber(row.lockedQty, 2)
                        )}
                      </td>

                      <td className="mono px-4 py-2.5 font-semibold text-[#fafafa]">
                        {formatNumber(totalHeld, 2)}
                      </td>

                      <td className="mono px-4 py-2.5 text-[#a1a1aa]">
                        {isEditing ? (
                          <Input
                            mono
                            type="number"
                            min={0}
                            step="any"
                            value={editAvgCost}
                            onChange={(e) => setEditAvgCost(e.target.value)}
                            className="w-24"
                          />
                        ) : (
                          `${formatNumber(row.avgCostEx, 2)} ex`
                        )}
                      </td>

                      <td className="mono px-4 py-2.5 font-medium text-[#e5c354]">
                        {formatInt(estVal)} ex
                      </td>

                      <td
                        className={`mono px-4 py-2.5 font-medium ${
                          pnl >= 0 ? 'text-[#34d399]' : 'text-[#fb7185]'
                        }`}
                      >
                        {formatSigned(pnl, ' ex', 1)}
                      </td>

                      <td className="px-4 py-2.5 text-right">
                        {isEditing ? (
                          <div className="inline-flex items-center gap-1">
                            <Button
                              size="sm"
                              variant="emerald"
                              disabled={savingEdit}
                              onClick={() => void saveInlineEdit(row)}
                            >
                              <Check className="h-3 w-3" />
                            </Button>
                            <Button
                              size="sm"
                              variant="ghost"
                              onClick={() => setEditingAssetId(null)}
                            >
                              <X className="h-3 w-3" />
                            </Button>
                          </div>
                        ) : (
                          <div className="inline-flex items-center gap-1">
                            <Button
                              size="sm"
                              variant="ghost"
                              onClick={() => startInlineEdit(row)}
                              title="Inline edit balance"
                            >
                              <Edit3 className="h-3.5 w-3.5" />
                            </Button>
                            <Button
                              size="sm"
                              variant="ghost"
                              onClick={() => void handleDeleteAsset(row)}
                              title={`Remove ${row.displayName}`}
                              className="text-[#a1a1aa] hover:text-[#fb7185]"
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </Button>
                          </div>
                        )}
                      </td>
                    </tr>
                  );
                })}
                {wallet.balances.length === 0 && (
                  <tr>
                    <td colSpan={8} className="px-4 py-10 text-center text-[#71717a]">
                      No assets seeded yet. Click{' '}
                      <strong className="text-[#e5c354]">Scan &ldquo;I Have&rdquo; Stash Picker</strong>{' '}
                      to seed your wallet automatically.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </Card>
      )}

      {/* Tab 2.3: Trade Journal */}
      {activeTab === 'journal' && (
        <Card>
          <CardHeader>
            <div>
              <CardTitle>Double-Entry Trade Journal</CardTitle>
              <CardDescription>
                Every claimed exchange slot posts balanced outflow (&minus;) / inflow (+) deltas to your multi-asset ledger.
              </CardDescription>
            </div>
            <Badge variant="zinc" className="mono">
              SQLite WAL
            </Badge>
          </CardHeader>
          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-left">
              <thead>
                <tr className="border-b border-[#27272a] bg-white/[0.015] text-[11px] font-semibold uppercase tracking-wider text-[#71717a]">
                  <th className="px-4 py-2.5">Time</th>
                  <th className="px-4 py-2.5">Event</th>
                  <th className="px-4 py-2.5">Spent (&minus;)</th>
                  <th className="px-4 py-2.5">Received (+)</th>
                  <th className="px-4 py-2.5">Realized P&amp;L</th>
                  <th className="px-4 py-2.5">Note</th>
                </tr>
              </thead>
              <tbody>
                {wallet.journal.map((entry) => {
                  const isRefund = entry.kind.toUpperCase().includes('CANCEL');
                  return (
                    <tr
                      key={entry.id}
                      className="border-b border-[#1e1e22] text-[12.5px] last:border-none hover:bg-white/[0.02]"
                    >
                      <td className="mono px-4 py-2.5 text-[#a1a1aa]">
                        {formatTimeShort(entry.timestampMs)}
                      </td>
                      <td className="px-4 py-2.5">
                        <Badge variant={isRefund ? 'zinc' : 'emerald'}>
                          {entry.kind}
                        </Badge>
                      </td>
                      <td className="mono px-4 py-2.5 text-[#fb7185]">
                        {entry.spentQty > 0
                          ? `-${formatNumber(entry.spentQty, 2)} ${formatAssetName(
                              entry.spentAsset
                            )}`
                          : '—'}
                      </td>
                      <td className="mono px-4 py-2.5 text-[#34d399]">
                        {entry.receivedQty > 0
                          ? `+${formatNumber(entry.receivedQty, 2)} ${formatAssetName(
                              entry.receivedAsset
                            )}`
                          : '—'}
                      </td>
                      <td
                        className={`mono px-4 py-2.5 font-medium ${
                          (entry.realizedPnlEx ?? 0) > 0
                            ? 'text-[#34d399]'
                            : (entry.realizedPnlEx ?? 0) < 0
                              ? 'text-[#fb7185]'
                              : 'text-[#71717a]'
                        }`}
                      >
                        {entry.realizedPnlEx !== undefined
                          ? formatSigned(entry.realizedPnlEx, ' ex', 1)
                          : '0.0 ex'}
                      </td>
                      <td className="px-4 py-2.5 text-[#a1a1aa]">{entry.note}</td>
                    </tr>
                  );
                })}
                {wallet.journal.length === 0 && (
                  <tr>
                    <td colSpan={6} className="px-4 py-10 text-center text-[#71717a]">
                      No double-entry journal rows yet. Claim an order in PoE 2 to log automatically.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </Card>
      )}

      {/* Stash Picker Modal */}
      <StashPickerModal
        open={pickerOpen}
        currencyCatalog={currencyCatalog}
        initialCandidates={externalWalletScan?.candidates ?? null}
        initialPagesCaptured={externalWalletScan?.pagesCaptured}
        onClearInitial={onClearExternalWalletScan}
        onClose={() => setPickerOpen(false)}
        onConfirm={onWalletUpdated}
        onNotify={onNotify}
      />
    </div>
  );
}
