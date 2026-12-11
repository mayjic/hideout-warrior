import { useState } from 'react';
import { AlertTriangle, Clock, Crosshair, Radio, Trash2 } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import type { LiveOrderBook, StaleWantedLeg } from '../types';

interface LiveCoveragePanelProps {
  liveBooks: LiveOrderBook[];
  staleWantedLegs: StaleWantedLeg[];
  onRejectBook: (haveId: string, wantId: string, league: string) => Promise<void>;
}

function fmtDuration(sec: number): string {
  if (sec < 60) return `${sec}s`;
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${m}m ${s}s`;
}

export function LiveCoveragePanel({
  liveBooks,
  staleWantedLegs,
  onRejectBook,
}: LiveCoveragePanelProps) {
  const [busyKey, setBusyKey] = useState<string | null>(null);

  const handleReject = async (b: LiveOrderBook) => {
    const key = `${b.have_id}|${b.want_id}`;
    setBusyKey(key);
    try {
      await onRejectBook(b.have_id, b.want_id, b.league);
    } finally {
      setBusyKey(null);
    }
  };

  return (
    <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
      <Card gem="alt">
        <CardHeader className="flex-row items-center justify-between gap-3 space-y-0">
          <div className="min-w-0">
            <CardTitle className="flex items-center gap-2">
              <Radio className="h-4 w-4 text-[var(--green)] shrink-0" />
              Live Order Books
            </CardTitle>
            <CardDescription className="mt-1">
              Real-time Alt tooltips pushed by Tailscale teammates
            </CardDescription>
          </div>
          <Badge variant="secondary" className="font-mono shrink-0">
            {liveBooks.length} cached
          </Badge>
        </CardHeader>

        <CardContent className="space-y-2.5">
          {liveBooks.length === 0 ? (
            <div className="obsidian-recess border-dashed p-8 text-center text-xs text-[var(--text-secondary)]">
              No live OCR scans pushed yet. Enable &ldquo;Push live OCR scans&rdquo; in the desktop app.
            </div>
          ) : (
            liveBooks.map((b) => {
              const key = `${b.have_id}|${b.want_id}`;
              return (
                <div
                  key={key}
                  className={`rounded-[7px] border p-3 text-xs ${
                    b.quarantined
                      ? 'border-[var(--red-border)] bg-red-950/30'
                      : b.is_fresh
                        ? 'border-[var(--green-border)] bg-emerald-950/25'
                        : 'border-[var(--obsidian-rim)] bg-[var(--obsidian-recess)] opacity-75'
                  }`}
                >
                  <div className="flex items-start justify-between gap-3">
                    <div className="space-y-1 min-w-0">
                      <div className="font-semibold text-[var(--text-primary)] truncate">
                        {b.have_name} &rarr; {b.want_name}
                      </div>
                      <div className="flex flex-wrap gap-3 text-[var(--text-secondary)] font-mono">
                        <span>Best: 1 : {b.best_ratio.toPrecision(4)}</span>
                        <span>Stock: {Math.round(b.total_visible_stock).toLocaleString()}</span>
                        <span>By: {b.submitted_by}</span>
                      </div>
                      {b.quarantined && b.quarantine_reason && (
                        <div className="text-[var(--red)]">{b.quarantine_reason}</div>
                      )}
                    </div>

                    <div className="flex items-center gap-2.5 shrink-0">
                      {b.quarantined ? (
                        <Badge variant="destructive">
                          <AlertTriangle className="h-3 w-3" /> QUARANTINED
                        </Badge>
                      ) : b.is_fresh ? (
                        <Badge variant="success" className="font-mono">
                          <Clock className="h-3 w-3" /> {fmtDuration(b.remaining_seconds)}
                        </Badge>
                      ) : (
                        <Badge variant="outline">EXPIRED</Badge>
                      )}
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        disabled={busyKey === key}
                        onClick={() => void handleReject(b)}
                        title="Remove / Reject live book"
                      >
                        <Trash2 className="h-3.5 w-3.5 text-[var(--red)]" />
                      </Button>
                    </div>
                  </div>
                </div>
              );
            })
          )}
        </CardContent>
      </Card>

      <Card>
        <CardHeader className="flex-row items-center justify-between gap-3 space-y-0">
          <div className="min-w-0">
            <CardTitle className="flex items-center gap-2">
              <Crosshair className="h-4 w-4 text-[var(--accent-bright)] shrink-0" />
              Wanted Legs (Verify Live)
            </CardTitle>
            <CardDescription className="mt-1">
              Top routes still using hourly estimates &mdash; hover in-game to fact-check
            </CardDescription>
          </div>
          <Badge variant="secondary" className="font-mono shrink-0">
            {staleWantedLegs.length} legs
          </Badge>
        </CardHeader>

        <CardContent className="space-y-2.5">
          {staleWantedLegs.length === 0 ? (
            <div className="obsidian-recess border-dashed p-8 text-center text-xs text-[var(--text-secondary)]">
              All top opportunity legs are live-verified or no opportunities loaded yet.
            </div>
          ) : (
            staleWantedLegs.map((leg) => (
              <div
                key={`${leg.have_id}|${leg.want_id}`}
                className="obsidian-recess flex items-center justify-between gap-3 p-3 text-xs min-w-0"
              >
                <div className="min-w-0">
                  <div className="font-semibold text-[var(--text-primary)] truncate">
                    {leg.have_name} &rarr; {leg.want_name}
                  </div>
                  <div className="text-[var(--text-secondary)] mt-0.5">
                    Used in {leg.count} top route(s) &bull; Vol {leg.hourly_volume_div.toFixed(0)} Div/h
                  </div>
                </div>
                <div className="text-right font-mono shrink-0">
                  <div className="font-bold text-[var(--green)]">+{leg.best_opp_roi_pct.toFixed(1)}%</div>
                  <div className="text-[var(--accent-bright)]">+{leg.best_opp_profit_div.toFixed(2)} Div</div>
                </div>
              </div>
            ))
          )}
        </CardContent>
      </Card>
    </div>
  );
}
