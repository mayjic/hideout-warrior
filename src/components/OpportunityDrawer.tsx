import { useEffect, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  Copy,
  Pin,
  X,
} from 'lucide-react';
import { Badge, Button, Card, CardContent, Input, Select } from '@/components/ui';
import { CurrencyIcon } from '@/components/CurrencyIcon';
import { PriceSparkline } from '@/components/PriceSparkline';
import { api } from '@/lib/api';
import { copyToClipboard, formatInt, formatNumber, formatPct, formatSigned } from '@/lib/format';
import type {
  ExecutionPlan,
  FlipStrategy,
  MarketPair,
  RouteLegInput,
  WalletSummary,
} from '@/types';

export interface OpportunityDrawerProps {
  pair: MarketPair | null;
  wallet: WalletSummary;
  budgetAmount: number;
  budgetCurrency: string;
  strategy: FlipStrategy | string;
  onStrategyChange: (s: FlipStrategy) => void;
  onPinPair: (pairId: string) => Promise<void>;
  onClose: () => void;
  onNotify: (msg: string, tone?: 'gold' | 'emerald' | 'rose' | 'zinc') => void;
}

export function OpportunityDrawer({
  pair,
  wallet,
  budgetAmount,
  budgetCurrency,
  strategy,
  onStrategyChange,
  onPinPair,
  onClose,
  onNotify,
}: OpportunityDrawerProps) {
  const [simAmount, setSimAmount] = useState<number>(Math.max(1, Math.round(budgetAmount || 100)));
  const [simCurrency, setSimCurrency] = useState<string>(budgetCurrency || 'exalted');
  const [plan, setPlan] = useState<ExecutionPlan | null>(null);
  const [historyValues, setHistoryValues] = useState<number[]>([]);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!pair) return;
    const firstLeg = pair.legs?.[0];
    const conversion = pair.executionPlan?.steps.find((step) => step.kind === 'convert');
    setSimAmount(Math.max(1, conversion?.haveQty ?? pair.executionPlan?.startBudgetInt ?? budgetAmount));
    setSimCurrency(conversion ? budgetCurrency : firstLeg?.haveAsset ?? budgetCurrency);
    setPlan(pair.executionPlan ?? null);
    setHistoryValues(pair.priceHistory ?? []);
    void api
      .getPairHistory(pair.id)
      .then((pts) => {
        if (pts.length > 0) {
          setHistoryValues(pts.map((p) => p.vwapRate));
        }
      })
      .catch(() => {});
  }, [pair, budgetAmount, budgetCurrency]);

  useEffect(() => {
    if (!pair) return;
    const legs: RouteLegInput[] =
      pair.legs && pair.legs.length > 0
        ? pair.legs
        : [
            {
              haveAsset: pair.quoteAsset,
              wantAsset: pair.baseAsset,
              haveName: pair.quoteName,
              wantName: pair.baseName,
              effectiveRatio: pair.lowRate > 0 ? 1 / pair.lowRate : 1 / Math.max(1e-6, pair.vwapRate),
              source: pair.source,
              fillablePct: 100,
            },
            {
              haveAsset: pair.baseAsset,
              wantAsset: pair.quoteAsset,
              haveName: pair.baseName,
              wantName: pair.quoteName,
              effectiveRatio: pair.highRate > 0 ? pair.highRate : pair.vwapRate,
              source: pair.source,
              fillablePct: 100,
            },
          ];

    let cancelled = false;
    setLoading(true);
    void api
      .simulateExecution({
        legs,
        budgetAmount: simAmount,
        budgetCurrency: simCurrency,
      })
      .then((res) => {
        if (!cancelled) setPlan(res);
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [pair, simAmount, simCurrency]);

  if (!pair) return null;

  const budgetAliases: Record<string, string[]> = {
    exalted: ['exalted', 'exalted_orb', 'exalted orb'],
    chaos: ['chaos', 'chaos_orb', 'chaos orb'],
    divine: ['divine', 'divine_orb', 'divine orb'],
  };
  const acceptedBudgetIds = budgetAliases[simCurrency] ?? [simCurrency.toLowerCase()];
  const selectedWalletBalance = wallet.balances.find(
    (balance) =>
      acceptedBudgetIds.includes(balance.assetId.toLowerCase()) ||
      acceptedBudgetIds.includes(balance.displayName.toLowerCase())
  );
  const walletTracked = wallet.balances.length > 0;
  const walletHeld = Math.floor(selectedWalletBalance?.freeQty ?? 0);
  const exceedsWallet = walletTracked && simAmount > walletHeld;

  const routeLabel =
    pair.path && pair.path.length >= 2
      ? pair.path.join(' → ')
      : `${pair.baseName} → ${pair.quoteName}`;

  return (
    <div className="fixed inset-0 z-50 flex justify-end bg-black/70 backdrop-blur-xs">
      <div className="flex h-full w-full max-w-[640px] flex-col gap-4 overflow-y-auto border-l border-[#27272a] bg-[#09090b] p-5 shadow-2xl">
        {/* Header */}
        <div className="flex items-start justify-between gap-3 border-b border-[#27272a] pb-3.5">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <CurrencyIcon
                assetId={pair.baseAsset}
                displayName={pair.baseName}
                iconUrl={pair.baseIconUrl}
                size="sm"
              />
              <h2 className="truncate text-[15px] font-semibold text-[#e5c354]">
                {routeLabel}
              </h2>
              <Badge variant={pair.kind === 'multihop' ? 'indigo' : 'gold'}>
                {pair.kind === 'multihop' ? 'MULTI-HOP' : 'SPREAD'}
              </Badge>
              {pair.isHighRisk && <Badge variant="rose">HIGH RISK</Badge>}
            </div>
            <div className="mt-1 text-[11.5px] text-[#a1a1aa]">
              {pair.source} &middot; Persistence {pair.persistenceHits}/{pair.persistenceWindow}h &middot;
              Winrate {Math.round(pair.winratePct)}% &middot; Fill ~{Math.round(pair.estFillTimeMin ?? 15)}m
            </div>
          </div>
          <Button size="sm" variant="ghost" onClick={onClose}>
            <X className="h-4 w-4" />
          </Button>
        </div>

        {/* Simulation Controls */}
        {(() => {
          return (
            <Card>
              <CardContent className="grid grid-cols-1 gap-3 pt-4 sm:grid-cols-3">
                <div>
                  <div className="mb-1 flex items-center justify-between text-[11px] text-[#71717a]">
                    <span>Trade Budget</span>
                    {walletHeld > 0 && (
                      <button
                        type="button"
                        onClick={() => setSimAmount(walletHeld)}
                        className="mono text-[#34d399] hover:underline cursor-pointer"
                        title="Use full wallet balance"
                      >
                        Wallet: {formatInt(walletHeld)} (Max)
                      </button>
                    )}
                  </div>
                  <Input
                    mono
                    type="number"
                    min={1}
                    step={1}
                    value={simAmount}
                    onChange={(e) => setSimAmount(Math.max(1, Math.round(Number(e.target.value) || 1)))}
                  />
                  {exceedsWallet && (
                    <div className="mt-1 text-[10.5px] text-[#fbbf24]">
                      Exceeds wallet ({formatInt(walletHeld)} free)
                    </div>
                  )}
                </div>
            <div>
              <div className="mb-1 text-[11px] text-[#71717a]">Budget Currency</div>
              <Select value={simCurrency} onChange={(e) => setSimCurrency(e.target.value)}>
                <option value="exalted">Exalted Orb</option>
                <option value="chaos">Chaos Orb</option>
                <option value="divine">Divine Orb</option>
                {pair.legs?.[0] && !['exalted', 'chaos', 'divine'].includes(pair.legs[0].haveAsset) && (
                  <option value={pair.legs[0].haveAsset}>{pair.legs[0].haveName}</option>
                )}
              </Select>
            </div>
            <div>
              <div className="mb-1 text-[11px] text-[#71717a]">Strategy</div>
              <Select
                value={strategy}
                onChange={(e) => onStrategyChange(e.target.value as FlipStrategy)}
              >
                <option value="fast_undercut">Fast Undercut</option>
                <option value="match_top">Match Top Book</option>
                <option value="patient_wall">Patient Wall-Beat</option>
                <option value="instant_sweep">Instant Sweep</option>
              </Select>
            </div>
              </CardContent>
            </Card>
          );
        })()}

        {exceedsWallet && (
          <div className="flex items-start gap-2 rounded-[9px] border border-[#f59e0b]/35 bg-[#f59e0b]/10 px-3.5 py-2.5 text-[12px] text-[#fbbf24]">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span>
              This plan uses {formatInt(simAmount)} {simCurrency}, while the tracked wallet has {formatInt(walletHeld)} free. Reduce the budget or use the wallet balance before treating the projected return as fundable.
            </span>
          </div>
        )}

        {/* Integer KPIs */}
        <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
          <div className="rounded-[9px] border border-[#27272a] bg-[#111113] p-3">
            <div className="text-[10.5px] uppercase text-[#71717a]">Integer ROI</div>
            <div className="mono mt-1 text-[15px] font-semibold text-[#34d399]">
              {formatPct(plan ? plan.netRoiPct : pair.spreadPct)}
            </div>
          </div>
          <div className="rounded-[9px] border border-[#27272a] bg-[#111113] p-3">
            <div className="text-[10.5px] uppercase text-[#71717a]">Net Profit</div>
            <div className="mono mt-1 text-[15px] font-semibold text-[#e5c354]">
              {plan && !exceedsWallet
                ? `${formatSigned(plan.netProfitQuoteInt, '', 0)} ${plan.startCurrency}`
                : plan
                  ? 'Not funded'
                  : '—'}
            </div>
          </div>
          <div className="rounded-[9px] border border-[#27272a] bg-[#111113] p-3">
            <div className="text-[10.5px] uppercase text-[#71717a]">Utilization</div>
            <div className="mono mt-1 text-[15px] font-semibold text-[#fafafa]">
              {plan ? `${formatNumber(plan.budgetUtilizationPct, 0)}%` : '—'}
            </div>
          </div>
          <div className="rounded-[9px] border border-[#27272a] bg-[#111113] p-3">
            <div className="text-[10.5px] uppercase text-[#71717a]">Risk Score</div>
            <div className={`mono mt-1 text-[15px] font-semibold ${pair.isHighRisk ? 'text-[#fb7185]' : 'text-[#34d399]'}`}>
              {Math.round(pair.riskScore ?? 0)} / 100
            </div>
          </div>
        </div>

        {/* Warning if not executable */}
        {plan && !plan.executable && plan.warning && (
          <div className="flex items-start gap-2 rounded-[9px] border border-[#f59e0b]/35 bg-[#f59e0b]/10 px-3.5 py-2.5 text-[12px] text-[#fbbf24]">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span>{plan.warning}</span>
          </div>
        )}

        {/* Whole-Integer Execution Steps */}
        <div className="flex flex-col gap-2">
          <div className="flex items-center justify-between text-[12px] font-semibold text-[#fafafa]">
            <span>Whole-Integer Execution Plan{plan ? ` · ${formatInt(plan.totalGold)} gold estimated` : ''}</span>
            {loading && <span className="text-[11px] text-[#71717a]">Simulating...</span>}
          </div>
          {(plan?.steps ?? []).map((s) => (
            <div
              key={`${s.step}-${s.kind}`}
              className="flex flex-wrap items-center justify-between gap-2 rounded-[9px] border border-[#27272a] bg-[#111113] px-3.5 py-2.5 text-[12px]"
            >
              <div className="flex items-center gap-2">
                <Badge variant={s.kind === 'convert' ? 'amber' : 'gold'}>
                  {s.kind === 'convert' ? 'STEP 0 · CONVERT' : `STEP ${s.step}`}
                </Badge>
                <span className="mono font-semibold text-[#fafafa]">
                  <span className="text-[10px] font-normal text-[#71717a]">I HAVE </span>
                  {formatInt(s.haveQty)} {s.haveName}
                </span>
                <ArrowRight className="h-3.5 w-3.5 text-[#d4af37]" />
                <span className="mono font-semibold text-[#34d399]">
                  <span className="text-[10px] font-normal text-[#71717a]">I WANT </span>
                  {formatInt(s.wantQty)} {s.wantName}
                </span>
              </div>
              <Button
                size="sm"
                variant="ghost"
                onClick={async () => {
                  const txt = `${s.wantQty} : ${s.haveQty}`;
                  await copyToClipboard(txt);
                  onNotify(`Copied Step ${s.step} ratio (${txt})`, 'gold');
                }}
              >
                <Copy className="h-3 w-3" />
                Copy
              </Button>
            </div>
          ))}
        </div>

        {/* Risk Flags */}
        {pair.riskFlags && pair.riskFlags.length > 0 && (
          <div className="flex flex-wrap gap-1.5">
            {pair.riskFlags.map((flag) => (
              <Badge key={flag} variant="rose">
                {flag}
              </Badge>
            ))}
          </div>
        )}

        {/* Historical Price Chart */}
        <div>
          <div className="mb-1.5 text-[12px] font-semibold text-[#fafafa]">
            Price History (VWAP Trend)
          </div>
          <PriceSparkline
            values={historyValues}
            positive={(pair.slope24hPct ?? 0) >= 0}
            mode="chart"
            unitLabel={pair.quoteName}
          />
        </div>

        {/* Footer Actions */}
        <div className="mt-auto flex items-center justify-end gap-2 border-t border-[#27272a] pt-3">
          <Button variant="default" onClick={onClose}>
            Close
          </Button>
          <Button
            variant="gold"
            onClick={async () => {
              await onPinPair(pair.id);
              onClose();
            }}
          >
            <Pin className="h-3.5 w-3.5" />
            Pin to Live Pathway
          </Button>
        </div>
      </div>
    </div>
  );
}
