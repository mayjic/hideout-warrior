const CATEGORY_LABELS: Record<string, string> = {
  abyss: 'Abyss',
  breach: 'Breach',
  catalysts: 'Catalysts',
  currency: 'Currency',
  delirium: 'Delirium',
  essences: 'Essences',
  expedition: 'Expedition',
  fragments: 'Fragments',
  incursion: 'Incursion',
  lineagesupportgems: 'Lineage Support Gems',
  omens: 'Omens',
  ritual: 'Ritual',
  runes: 'Runes',
  soulcores: 'Soul Cores',
  talismans: 'Talismans',
  waystones: 'Waystones',
};

export function formatCategoryLabel(slug: string): string {
  const raw = slug.trim();
  if (!raw || raw === 'ALL') return 'All Categories';
  const key = raw.toLowerCase().replace(/[\s_-]+/g, '');
  if (CATEGORY_LABELS[key]) return CATEGORY_LABELS[key];
  return raw
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .replace(/[-_]+/g, ' ')
    .replace(/\b\w/g, (ch) => ch.toUpperCase());
}
