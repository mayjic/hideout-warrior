import { useEffect, useState } from 'react';
import { cn } from '@/lib/utils';
import { getCurrencyStyle } from '@/lib/format';

export interface CurrencyIconProps {
  assetId: string;
  displayName?: string;
  iconUrl?: string | null;
  size?: 'sm' | 'md';
  desaturated?: boolean;
  className?: string;
}

export function CurrencyIcon({
  assetId,
  displayName,
  iconUrl,
  size = 'md',
  desaturated = false,
  className,
}: CurrencyIconProps) {
  const [imgFailed, setImgFailed] = useState(false);

  useEffect(() => {
    setImgFailed(false);
  }, [iconUrl]);

  const style = getCurrencyStyle(assetId, displayName);
  const sizeClass =
    size === 'sm'
      ? 'h-[22px] w-[22px] rounded-[6px] text-[9.5px]'
      : 'h-[28px] w-[28px] rounded-[8px] text-[11px]';

  if (iconUrl && !imgFailed) {
    return (
      <span
        className={cn(
          'inline-grid shrink-0 place-items-center overflow-hidden border bg-[#0c0c0e]',
          style.borderClass,
          sizeClass,
          desaturated && 'opacity-45 grayscale',
          className
        )}
      >
        <img
          src={iconUrl}
          alt={displayName || assetId}
          onError={() => setImgFailed(true)}
          className="h-full w-full object-contain p-0.5"
        />
      </span>
    );
  }

  return (
    <span
      className={cn(
        'mono inline-grid shrink-0 place-items-center border font-bold select-none',
        style.bgClass,
        style.textClass,
        style.borderClass,
        sizeClass,
        desaturated && 'opacity-45 grayscale',
        className
      )}
      title={displayName || assetId}
    >
      {style.code}
    </span>
  );
}
