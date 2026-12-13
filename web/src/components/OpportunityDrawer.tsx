import { useEffect, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  ArrowRightLeft,
  Lock,
  Radio,
  Unlock,
  X,
} from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { Spinner } from '@/components/ui/spinner';
import { simulateExecution } from '../lib/api';
import type { BudgetCurrency, ExecutionPlan, FlipClaim, FlipStrategy, Opportunity } from '../types';
import { PriceHistoryChart } from './PriceHistoryChart';

interface OpportunityDrawerProps {
  opportunity: Opportunity | null;
  claim: FlipClaim | null;
  currentUser: string;
  league?: string;
  strategy: FlipStrategy;
  budgetDiv: number | null;
  budgetCurrency: BudgetCurrency;
  divineToExalt: number;
  chaosToExalt: number;
  onStrategyChange: (s: FlipStrategy) => void;
  onClose: () => void;
  onToggleClaim: (oppId: string) => void;
}

const CURRENCY_META: Record<BudgetCurrency, { label: string; short: string }> = {
  exalt: { label: 'Exalted Orb', short: 'Ex' },
  chaos: { label: 'Chaos Orb', short: 'Chaos' },
  divine: { label: 'Divine Orb', short: 'Div' },
};

const STRATEGY_NAMES: Record<FlipStrategy, string> = {
  fast_undercut: 'Fast Undercut (Queue #1)',
  match_top: 'Match Top Book',
  patient_wall: 'Patient Wall-Beat',
  instant_sweep: 'Instant Sweep',
};

export function OpportunityDrawer({
  opportunity,
  claim,
  currentUser,
  league,
  strategy,
  budgetDiv,
  budgetCurrency,
  divineToExalt,
  chaosToExalt,
  onStrategyChange,
  onClose,
  onToggleClaim,
}: OpportunityDrawerProps) {
  const divRate = divineToExalt > 0 ? divineToExalt : 100;
  const chaosRate = chaosToExalt > 0 ? chaosToExalt : 4;

  const toCurrencyUnits = (divAmt: number): number => {
    if (budgetCurrency === 'exalt') return divAmt * divRate;
    if (budgetCurrency === 'chaos') return divAmt * (divRate / Math.max(0.01, chaosRate));
    return divAmt;
  };

  const defaultSimAmount = () => {
    const baseDiv = budgetDiv && budgetDiv > 0 ? budgetDiv : opportunity?.deployable_cap_div || 1;
    return Math.max(1, Math.round(toCurrencyUnits(baseDiv)));
  };

  const [simSizeUnits, setSimSizeUnits] = useState<number>(defaultSimAmount);
  const [execPlan, setExecPlan] = useState<ExecutionPlan | null>(null);
  const [simLoading, setSimLoading] = useState<boolean>(false);

  useEffect(() => {
    if (opportunity) {
      setSimSizeUnits(defaultSimAmount());
    } else {
      setExecPlan(null);
    }
  }, [opportunity?.opportunity_id, budgetDiv, budgetCurrency]);

  useEffect(() => {
    if (!opportunity) return;
    let cancelled = false;
    setSimLoading(true);
    simulateExecution({
      legs: opportunity.legs,
      budget_amount: simSizeUnits,
      budget_currency: budgetCurrency,
      league,
    })
      .then((res) => {
        if (!cancelled) setExecPlan(res);
      })
      .catch(() => {
        if (!cancelled) setExecPlan(null);
      })
      .finally(() => {
        if (!cancelled) setSimLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [opportunity, simSizeUnits, budgetCurrency, league]);

  if (!opportunity) return null;

  const cMeta = CURRENCY_META[budgetCurrency];
  const isClaimedByMe =
    claim?.claimed_by?.toLowerCase() === currentUser.trim().toLowerCase();
  const firstLeg = opportunity.legs[0];
  const claimColor = claim?.claimed_by_color || '#fbbf24';

  return (
    <div className="fixed inset-0 z-50 flex justify-end bg-black/75 backdrop-blur-xs">
      <div className="h-full w-full max-w-2xl overflow-y-auto border-l-4 border-[var(--obsidian-rim)] bg-[var(--bg-base)] p-6 space-y-5 shadow-2xl">
        {/* Header */}
        <div className="flex items-start justify-between gap-3 border-b border-[var(--obsidian-rim)] pb-3.5">
          <div>
            <div className="flex flex-wrap items-center gap-3">
              <h2 className="font-display text-base leading-snug text-[var(--accent-bright)]">
                {opportunity.path.join(' \u2192 ')}
              </h2>
              {opportunity.has_live_override && (
                <Badge variant="success">
                  <Radio className="h-3 w-3" /> {opportunity.live_leg_count} LIVE
                </Badge>
              )}
            </div>
            <p className="text-xs text-[var(--text-secondary)] mt-1">
              {opportunity.kind.toUpperCase()} &bull; {opportunity.pricing_mode} &bull;{' '}
              Persistence {opportunity.persistence_hits}/{opportunity.persistence_window} (
              {opportunity.spread_trend}) &bull; Winrate {opportunity.trend_winrate_pct.toFixed(0)}%
            </p>
          </div>
          <Button type="button" variant="outline" size="icon" onClick={onClose}>
            <X className="h-4 w-4" />
          </Button>
        </div>

        {/* Claim + Strategy + Trade Size Controls */}
        <Card gem="none">
          <CardContent className="grid grid-cols-1 sm:grid-cols-3 gap-4 p-5">
            <div className="space-y-1.5">
              <Label htmlFor="drawer-sim-size">Trade Size ({cMeta.short})</Label>
              <Input
                id="drawer-sim-size"
                type="number"
                min="1"
                step="1"
                value={simSizeUnits}
                onChange={(e) => setSimSizeUnits(Math.max(1, Math.round(Number(e.target.value) || 1)))}
                className="font-mono"
              />
            </div>

            <div className="space-y-1.5">
              <Label htmlFor="drawer-strategy">Flip Strategy</Label>
              <Select
                value={strategy}
                onValueChange={(v) => onStrategyChange(v as FlipStrategy)}
              >
                <SelectTrigger id="drawer-strategy">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {(Object.keys(STRATEGY_NAMES) as FlipStrategy[]).map((k) => (
                    <SelectItem key={k} value={k}>
                      {STRATEGY_NAMES[k]}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>

            <div className="flex flex-col justify-end">
              <Button
                type="button"
                variant={claim ? 'secondary' : 'primary'}
                onClick={() => onToggleClaim(opportunity.opportunity_id)}
                style={claim ? { color: claimColor } : undefined}
              >
                {claim ? <Lock className="h-3.5 w-3.5" /> : <Unlock className="h-3.5 w-3.5" />}
                {claim
                  ? isClaimedByMe
                    ? 'Claimed by You'
                    : `Claimed: ${claim.claimed_by}`
                  : 'Claim Flip (15m)'}
              </Button>
            </div>
          </CardContent>
        </Card>

        {/* Summary KPIs (sourced from Python ExecutionPlan) */}
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
          <div className="obsidian-recess p-3.5">
            <div className="text-[11px] uppercase tracking-wider text-[var(--text-secondary)]">Integer ROI</div>
            <div className="text-sm font-bold text-[var(--green)] font-mono mt-1">
              +{execPlan ? execPlan.net_roi_pct.toFixed(1) : opportunity.roi_pct.toFixed(1)}%
            </div>
          </div>
          <div className="obsidian-recess p-3.5">
            <div className="text-[11px] uppercase tracking-wider text-[var(--text-secondary)]">
              Net Profit
            </div>
            <div className="text-sm font-bold text-[var(--accent-bright)] font-mono mt-1">
              {execPlan
                ? `+${execPlan.net_profit_quote_int} ${execPlan.start_currency || cMeta.short}`
                : '...'}
            </div>
            {execPlan && execPlan.executable && (
              <div className="text-[11px] text-[var(--text-muted)] font-mono mt-0.5">
                {execPlan.deployed_quote_int} &rarr; {execPlan.gross_return_quote_int}
              </div>
            )}
          </div>
          <div className="obsidian-recess p-3.5">
            <div className="text-[11px] uppercase tracking-wider text-[var(--text-secondary)]">Speed / Vol</div>
            <div className="text-sm font-bold text-[var(--text-primary)] font-mono mt-1">
              {opportunity.speed_label || 'MED'} ({opportunity.max_safe_cap_div.toFixed(0)} D/h)
            </div>
          </div>
          <div className="obsidian-recess p-3.5">
            <div className="text-[11px] uppercase tracking-wider text-[var(--text-secondary)]">Safety</div>
            <div className="text-sm font-bold text-[var(--text-primary)] font-mono mt-1">
              {opportunity.safety_grade || 'CAUTION'}
            </div>
            {opportunity.safety_reason && (
              <div className="text-[11px] text-[var(--text-secondary)] mt-1 leading-snug">
                {opportunity.safety_reason}
              </div>
            )}
          </div>
        </div>

        {execPlan?.warning && (
          <div className="flex items-start gap-2.5 rounded-[7px] border border-amber-500/50 bg-amber-950/35 p-3 text-xs leading-relaxed text-amber-200">
            <AlertTriangle className="h-4 w-4 shrink-0 mt-0.5" />
            <span>{execPlan.warning}</span>
          </div>
        )}

        {/* Step-by-Step Route Legs (100% Python-computed whole integers) */}
        <div className="space-y-2.5">
          <div className="flex items-center justify-between">
            <h3 className="font-display text-sm text-[var(--silver-bright)]">
              Route Execution Steps
            </h3>
            {simLoading && <Spinner className="h-3.5 w-3.5" />}
          </div>

          {(execPlan?.steps ?? []).map((s) => (
            <div
              key={`${s.step}-${s.have_name}-${s.want_name}`}
              className={`rounded-[7px] border p-3.5 text-xs space-y-1.5 ${
                s.kind === 'convert'
                  ? 'border-sky-400/40 bg-sky-950/25'
                  : s.source.startsWith('LIVE')
                    ? 'border-[var(--green-border)] bg-emerald-950/25'
                    : 'border-[var(--obsidian-rim)] bg-[var(--obsidian-mid)]'
              }`}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-1.5 font-semibold text-[var(--text-primary)]">
                  {s.kind === 'convert' ? (
                    <>
                      <ArrowRightLeft className="h-3.5 w-3.5 text-sky-300" />
                      <span className="text-sky-200">Step 0 (Auto-Convert):</span>
                    </>
                  ) : (
                    <span className="text-[var(--accent-bright)]">Step {s.step}:</span>
                  )}
                  <span>{s.have_name}</span>
                  <ArrowRight className="h-3.5 w-3.5 text-[var(--text-muted)]" />
                  <span>{s.want_name}</span>
                </div>
                <Badge
                  variant={
                    s.kind === 'convert'
                      ? 'info'
                      : s.source.startsWith('LIVE')
                        ? 'success'
                        : 'outline'
                  }
                >
                  {s.source}
                </Badge>
              </div>
              <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-xs text-[var(--text-secondary)]">
                <span>
                  Put <strong className="text-[var(--text-primary)]">{s.have_qty} {s.have_name}</strong> in I HAVE &rarr; Get{' '}
                  <strong className={s.kind === 'convert' ? 'text-sky-300' : 'text-[var(--green)]'}>
                    {s.want_qty} {s.want_name}
                  </strong>{' '}
                  in I WANT
                </span>
                <span>
                  Rate: {s.rate}
                  {s.note ? ` \u2022 ${s.note}` : ''}
                </span>
              </div>
            </div>
          ))}
        </div>

        {/* Price History Chart */}
        {firstLeg && (
          <PriceHistoryChart
            haveName={firstLeg.have_name}
            wantName={firstLeg.want_name}
            league={league}
          />
        )}
      </div>
    </div>
  );
}
