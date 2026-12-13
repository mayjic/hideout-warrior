import type {
  BoardResponse,
  BudgetCurrency,
  ExecutionPlan,
  FlipClaim,
  FlipStrategy,
  HistoryPoint,
  MarketSource,
  OpportunityLeg,
  PricingModeFilter,
  UserIdentity,
} from '../types';

const NICK_KEY = 'hw_user_nickname';

export function getSavedNickname(): string {
  try {
    return localStorage.getItem(NICK_KEY) || 'Trader';
  } catch {
    return 'Trader';
  }
}

export function setSavedNickname(name: string): void {
  try {
    localStorage.setItem(NICK_KEY, name);
  } catch {
    // ignore storage failures
  }
}

function buildUrl(path: string, apiBase = ''): string {
  const cleanBase = apiBase.trim().replace(/\/+$/, '');
  return cleanBase ? `${cleanBase}${path}` : path;
}

export async function fetchLeagues(apiBase = ''): Promise<{
  leagues: string[];
  default_league: string;
}> {
  const res = await fetch(buildUrl('/api/leagues', apiBase));
  if (!res.ok) throw new Error('Failed to load leagues');
  return res.json();
}

export async function fetchMe(apiBase = ''): Promise<{
  identity: UserIdentity;
  profile_colors?: string[];
  version: string;
}> {
  const res = await fetch(buildUrl('/api/me', apiBase));
  if (!res.ok) throw new Error('Failed to load user identity');
  return res.json();
}

export async function updateProfile(
  displayName: string,
  color?: string,
  apiBase = '',
): Promise<{ identity: UserIdentity; profile_colors?: string[] }> {
  const res = await fetch(buildUrl('/api/profile', apiBase), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ display_name: displayName, color }),
  });
  if (!res.ok) throw new Error(`Profile update failed (${res.status})`);
  return res.json();
}

export interface BoardQueryParams {
  league?: string;
  source: MarketSource;
  strategy: FlipStrategy;
  mode: PricingModeFilter;
  steps: number;
  budget: string;
  budgetCurrency?: BudgetCurrency;
  budgetCheck: boolean;
  skipThinWalls: boolean;
  minRoi: string;
  q: string;
  refresh?: boolean;
  apiBase?: string;
}

export async function fetchBoard(params: BoardQueryParams): Promise<BoardResponse> {
  const qs = new URLSearchParams({
    source: params.source,
    strategy: params.strategy,
    mode: params.mode,
    steps: String(params.steps),
    budget_check: String(params.budgetCheck),
    skip_thin_walls: String(params.skipThinWalls),
  });
  if (params.league && params.league.trim()) {
    qs.set('league', params.league.trim());
  }
  if (params.budgetCurrency) {
    qs.set('budget_currency', params.budgetCurrency);
  }
  const b = Number(params.budget);
  if (params.budget.trim() && Number.isFinite(b) && b > 0) {
    qs.set('budget', String(b));
  }
  const mr = Number(params.minRoi);
  if (params.minRoi.trim() && Number.isFinite(mr) && mr >= 0) {
    qs.set('min_roi', String(mr));
  }
  if (params.q.trim()) {
    qs.set('q', params.q.trim());
  }
  if (params.refresh) {
    qs.set('refresh', 'true');
  }
  const res = await fetch(buildUrl(`/api/board?${qs.toString()}`, params.apiBase));
  if (!res.ok) throw new Error(`Board request failed (${res.status})`);
  return res.json();
}

export async function fetchPairHistory(
  have: string,
  want: string,
  rangeHours = 168,
  league = '',
  apiBase = '',
): Promise<{ points: HistoryPoint[] }> {
  const qs = new URLSearchParams({
    have,
    want,
    range_hours: String(rangeHours),
  });
  if (league.trim()) {
    qs.set('league', league.trim());
  }
  const res = await fetch(buildUrl(`/api/history?${qs.toString()}`, apiBase));
  if (!res.ok) throw new Error(`History request failed (${res.status})`);
  return res.json();
}

export async function toggleClaim(
  opportunityId: string,
  userName: string,
  apiBase = '',
): Promise<{ claimed: boolean; claims: FlipClaim[] }> {
  const res = await fetch(buildUrl('/api/claims/toggle', apiBase), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ opportunity_id: opportunityId, user_name: userName }),
  });
  if (!res.ok) throw new Error(`Claim failed (${res.status})`);
  return res.json();
}

export async function rejectLiveBook(
  haveId: string,
  wantId: string,
  league: string,
  apiBase = '',
): Promise<{ deleted: boolean }> {
  const res = await fetch(buildUrl('/api/ocr/reject', apiBase), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ have_id: haveId, want_id: wantId, league }),
  });
  if (!res.ok) throw new Error(`Reject failed (${res.status})`);
  return res.json();
}

export async function simulateExecution(
  params: {
    legs: OpportunityLeg[];
    budget_amount: number;
    budget_currency: BudgetCurrency;
    league?: string;
  },
  apiBase = '',
): Promise<ExecutionPlan> {
  const res = await fetch(buildUrl('/api/simulate', apiBase), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(params),
  });
  if (!res.ok) throw new Error(`Simulate failed (${res.status})`);
  return res.json();
}
