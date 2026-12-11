import { BookOpen, Coins, Compass, Radio, ShieldCheck, Users } from 'lucide-react';
import { Badge } from '@/components/ui/8bit/badge';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/8bit/card';

export function ManualBook() {
  return (
    <div className="space-y-5 px-1.5 text-xs leading-relaxed text-[#dfd2bc]">
      <Card font="normal">
        <CardHeader font="retro" className="pb-2">
          <CardTitle font="retro" className="flex items-center gap-2.5 text-sm text-[#e3c47a]">
            <BookOpen className="h-4 w-4 shrink-0" />
            Tome of Hideout Flipping
          </CardTitle>
        </CardHeader>
        <CardContent font="normal" className="text-[#c7b89e] pt-1">
          Hideout Warrior combines Path of Exile 2 Currency Exchange snapshots (GGG Hourly + poe2scout intra-hour)
          with live in-game Alt-hold OCR scans pushed by your Tailscale group. Use this guide to read every column,
          strategy, and risk signal clearly.
        </CardContent>
      </Card>

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
        <Card font="normal">
          <CardHeader font="retro" className="pb-2">
            <CardTitle font="retro" className="flex items-center gap-2 text-xs text-[#e3c47a]">
              <Compass className="h-4 w-4 shrink-0" /> 1. Reading the Board
            </CardTitle>
          </CardHeader>
          <CardContent font="normal">
            <ul className="space-y-2.5 text-[#c7b89e]">
              <li>
                <strong className="text-[#ebe0cc]">Pair / Route:</strong> Direct spread flips show{' '}
                <span className="text-[#e3c47a]">Item / Quote</span> (buy cheap with limit bid, sell high with limit ask).
                Multi-hop cycles (<span className="text-[#e3c47a]">Div &rarr; Item &rarr; Chaos &rarr; Div</span>) chain
                2–4 trades back to Divine Orbs.
              </li>
              <li className="flex flex-wrap items-center gap-2">
                <strong className="text-[#ebe0cc]">Data Tag:</strong>
                <Badge font="normal" className="bg-emerald-700 border-emerald-700 text-white text-[10px]">
                  LIVE
                </Badge>
                <span>= recent Alt OCR;</span>
                <Badge font="normal" variant="secondary" className="text-[10px]">
                  Limit
                </Badge>
                <span>= passive spread;</span>
                <Badge font="normal" variant="outline" className="text-[10px]">
                  VWAP
                </Badge>
                <span>= executed arb.</span>
              </li>
              <li>
                <strong className="text-[#ebe0cc]">Safe Cap (Div/h):</strong> Estimated hourly capacity you can cycle
                without eating the entire order book. Stay within Safe Cap for reliable fills.
              </li>
              <li>
                <strong className="text-[#ebe0cc]">Persist &amp; Winrate:</strong> How many recent hours this spread
                stayed open (e.g., <span className="font-mono text-[#ebe0cc]">4/6 (Widening)</span>) and backtested
                probability of exiting profitably within 3 hours without getting dumped on.
              </li>
            </ul>
          </CardContent>
        </Card>

        <Card font="normal">
          <CardHeader font="retro" className="pb-2">
            <CardTitle font="retro" className="flex items-center gap-2 text-xs text-[#e3c47a]">
              <Coins className="h-4 w-4 shrink-0" /> 2. Strategies &amp; Thin Walls
            </CardTitle>
          </CardHeader>
          <CardContent font="normal">
            <ul className="space-y-2.5 text-[#c7b89e]">
              <li>
                <strong className="text-[#e3c47a]">Fast Undercut (Queue #1):</strong> Posts 1 tick better than the top
                real Bid and Ask so your order sits at the very front of the queue for fast turnover.
              </li>
              <li>
                <strong className="text-[#e3c47a]">Match Top Book:</strong> Joins the top real Bid and Ask directly
                (saves 1 tick per side on tight spreads, fills behind existing stock).
              </li>
              <li>
                <strong className="text-[#e3c47a]">Patient Wall-Beat:</strong> Parks just in front of a heavy support/resistance
                stock wall (5×+ deeper than tiny front orders) for safer, higher-margin fills.
              </li>
              <li>
                <strong className="text-[#e3c47a]">Instant Sweep:</strong> Immediate market fill (crossing the spread).
                Mainly useful to verify pure multi-hop arbitrage.
              </li>
              <li>
                <strong className="text-[#4ade80]">Skip Thin Walls:</strong> Ignores fake/dust front rows (e.g. Stock 2
                before a Stock 1,500 wall) on live OCR books so troll orders never skew your target ratio.
              </li>
            </ul>
          </CardContent>
        </Card>

        <Card font="normal">
          <CardHeader font="retro" className="pb-2">
            <CardTitle font="retro" className="flex items-center gap-2 text-xs text-[#e3c47a]">
              <ShieldCheck className="h-4 w-4 shrink-0" /> 3. Bankroll &amp; &lt;1u Rule
            </CardTitle>
          </CardHeader>
          <CardContent font="normal">
            <ul className="space-y-2.5 text-[#c7b89e]">
              <li>
                PoE 2&apos;s Currency Exchange only accepts <strong className="text-[#ebe0cc]">whole integer units</strong>{' '}
                (you cannot list 0.45 of an Astrid&apos;s Creativity).
              </li>
              <li className="flex flex-wrap items-center gap-2">
                <span>When a row shows</span>
                <Badge font="normal" variant="outline" className="text-[10px] text-amber-300 border-amber-600">
                  &lt;1u
                </Badge>
                <span>your current Bankroll cannot buy even 1 whole unit of the target item.</span>
              </li>
              <li>
                Enable <strong className="text-[#e3c47a]">Budget Check</strong> to hide unfillable or sub-1u
                routes for your Divine bankroll.
              </li>
            </ul>
          </CardContent>
        </Card>

        <Card font="normal">
          <CardHeader font="retro" className="pb-2">
            <CardTitle font="retro" className="flex items-center gap-2 text-xs text-[#e3c47a]">
              <Radio className="h-4 w-4 shrink-0" /> 4. Live OCR &amp; Team Claims
            </CardTitle>
          </CardHeader>
          <CardContent font="normal">
            <ul className="space-y-2.5 text-[#c7b89e]">
              <li>
                <strong className="text-[#ebe0cc]">Desktop OCR App:</strong> Calibrate{' '}
                <span className="text-[#e3c47a]">ALT Box</span>, <span className="text-[#e3c47a]">I WANT</span>, and{' '}
                <span className="text-[#e3c47a]">I HAVE</span> once. Toggle <em>Push Live OCR</em> to share every Alt
                hover with your team (bridge pairs 5m, item pairs 15m; wild &gt;4× outliers quarantined).
              </li>
              <li>
                <span className="inline-flex items-center gap-1 text-[#ebe0cc] font-semibold">
                  <Users className="h-3.5 w-3.5 text-[#e3c47a]" /> Profile &amp; Claims:
                </span>{' '}
                Your Tailscale IP is bound to a persistent name &amp; color badge in SQLite. Customize it in the top
                bar and click <strong className="text-[#ebe0cc]">Claim</strong> to reserve a flip for 15 minutes so
                teammates don&apos;t undercut each other.
              </li>
            </ul>
          </CardContent>
        </Card>
      </div>
    </div>
  );
}
