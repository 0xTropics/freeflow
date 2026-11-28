export function BrandMark({ className = "w-7 h-7" }: { className?: string }) {
  return (
    <svg viewBox="0 0 256 256" fill="none" className={className} aria-hidden="true">
      <rect
        x="12"
        y="12"
        width="232"
        height="232"
        rx="56"
        fill="#111115"
        stroke="rgba(255,255,255,0.12)"
        strokeWidth="6"
      />
      <path
        d="M 76 164 C 82 96, 134 70, 180 92"
        stroke="#10B981"
        strokeWidth="16"
        strokeLinecap="round"
        opacity="0.25"
      />
      <path
        d="M 76 164 C 82 96, 134 70, 180 92"
        stroke="#34D399"
        strokeWidth="10"
        strokeLinecap="round"
      />
      <path
        d="M 180 92 C 174 160, 122 186, 76 164"
        stroke="#34D399"
        strokeWidth="5"
        strokeLinecap="round"
        strokeDasharray="6 10"
        opacity="0.45"
      />
      <circle cx="76" cy="164" r="24" fill="#09090B" stroke="#10B981" strokeWidth="8" />
      <circle cx="76" cy="164" r="9" fill="#34D399" />
      <circle cx="180" cy="92" r="24" fill="#09090B" stroke="#34D399" strokeWidth="8" />
      <circle cx="180" cy="92" r="9" fill="#F4F4F5" />
    </svg>
  );
}
