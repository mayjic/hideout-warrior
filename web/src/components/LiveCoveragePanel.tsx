import { useState } from 'react';
import { AlertTriangle, Clock, Crosshair, Radio, Trash2 } from 'lucide-react';
import { Badge } from '@/components/ui/8bit/badge';
import { Button } from '@/components/ui/8bit/button';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/8bit/card';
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
    <div className="grid grid-cols-1 lg:grid-cols-2 gap-5 px-1.5">
      <Card font="normal">
        <CardHeader font="retro" className="flex flex-row items-center justify-between gap-3 pb-2">
          <div>
            <CardTitle font="retro" className="flex items-center gap-2 text-xs text-[#e3c47a]">
              <Radio className="h-4 w-4 text-[#4ade80] shrink-0" />
              Live Order Books
            </CardTitle>
            <CardDescription font="normal" className="text-xs mt-1">
              Real-time Alt tooltips pushed by Tailscale teammates
            </CardDescription>
          </div>
          <Badge font="normal" variant="secondary" className="font-mono text-xs">
            {liveBooks.length} cached
          </Badge>
        </CardHeader>

        <CardContent font="normal" className="space-y-2.5">
          {liveBooks.length === 0 ? (
            <div className="rounded border border-dashed border-[#4a3922] p-8 text-center text-xs text-[#9c8d77]">
              No live OCR scans pushed yet. Enable &ldquo;Push live OCR scans&rdquo; in the desktop app.
            </div>
          ) : (
            liveBooks.map((b) => {
              const key = `${b.have_id}|${b.want_id}`;
              return (
                <div
                  key={key}
                  className={`rounded border p-3 text-xs ${
                    b.quarantined
                      ? 'border-[#f87171]/60 bg-[#220e0e]'
                      : b.is_fresh
                        ? 'border-[#4ade80]/50 bg-[#0e1a14]'
                        : 'border-[#4a3922] bg-[#120e0b] opacity-75'
                  }`}
                >
                  <div className="flex items-start justify-between gap-3">
                    <div className="space-y-1">
                      <div className="font-bold text-[#ebe0cc]">
                        {b.have_name} &rarr; {b.want_name}
                      </div>
                      <div className="flex flex-wrap gap-3 text-[#c7b89e] font-mono">
                        <span>Best: 1 : {b.best_ratio.toPrecision(4)}</span>
                        <span>Stock: {Math.round(b.total_visible_stock).toLocaleString()}</span>
                        <span>By: {b.submitted_by}</span>
                      </div>
                      {b.quarantined && b.quarantine_reason && (
                        <div className="text-[#f87171]">{b.quarantine_reason}</div>
                      )}
                    </div>

                    <div className="flex items-center gap-3 shrink-0">
                      {b.quarantined ? (
                        <Badge font="normal" variant="destructive" className="text-[10px]">
                          <AlertTriangle className="h-3 w-3 mr-1" /> QUARANTINED
                        </Badge>
                      ) : b.is_fresh ? (
                        <Badge
                          font="normal"
                          className="bg-emerald-800 border-emerald-700 text-emerald-100 font-mono text-[10px]"
                        >
                          <Clock className="h-3 w-3 mr-1" /> {fmtDuration(b.remaining_seconds)}
                        </Badge>
                      ) : (
                        <Badge font="normal" variant="outline" className="text-[10px]">
                          EXPIRED
                        </Badge>
                      )}
                      <Button
                        type="button"
                        font="normal"
                        variant="outline"
                        size="sm"
                        disabled={busyKey === key}
                        onClick={() => void handleReject(b)}
                        title="Remove / Reject live book"
                      >
                        <Trash2 className="h-3.5 w-3.5 text-[#f87171]" />
                      </Button>
                    </div>
                  </div>
                </div>
              );
            })
          )}
        </CardContent>
      </Card>

      <Card font="normal">
        <CardHeader font="retro" className="flex flex-row items-center justify-between gap-3 pb-2">
          <div>
            <CardTitle font="retro" className="flex items-center gap-2 text-xs text-[#e3c47a]">
              <Crosshair className="h-4 w-4 text-[#fbbf24] shrink-0" />
              Wanted Legs (Verify Live)
            </CardTitle>
            <CardDescription font="normal" className="text-xs mt-1">
              Top routes still using hourly estimates &mdash; hover in-game to fact-check
            </CardDescription>
          </div>
          <Badge font="normal" variant="secondary" className="font-mono text-xs">
            {staleWantedLegs.length} legs
          </Badge>
        </CardHeader>

        <CardContent font="normal" className="space-y-2.5">
          {staleWantedLegs.length === 0 ? (
            <div className="rounded border border-dashed border-[#4a3922] p-8 text-center text-xs text-[#9c8d77]">
              All top opportunity legs are live-verified or no opportunities loaded yet.
            </div>
          ) : (
            staleWantedLegs.map((leg) => (
              <div
                key={`${leg.have_id}|${leg.want_id}`}
                className="flex items-center justify-between gap-3 rounded border border-[#4a3922] bg-[#120e0b] p-3 text-xs"
              >
                <div>
                  <div className="font-semibold text-[#ebe0cc]">
                    {leg.have_name} &rarr; {leg.want_name}
                  </div>
                  <div className="text-[#9c8d77] mt-0.5">
                    Used in {leg.count} top route(s) &bull; Vol {leg.hourly_volume_div.toFixed(0)} Div/h
                  </div>
                </div>
                <div className="text-right font-mono shrink-0">
                  <div className="font-bold text-[#4ade80]">+{leg.best_opp_roi_pct.toFixed(1)}%</div>
                  <div className="text-[#e3c47a]">+{leg.best_opp_profit_div.toFixed(2)} Div</div>
                </div>
              </div>
            ))
          )}
        </CardContent>
      </Card>
    </div>
  );
}
