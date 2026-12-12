import { cn } from "@/lib/utils";

const variantStyles = {
  neutral: "bg-slate-100 text-ink/80",
  yes: "bg-[#e6f7f0] text-[#087657]",
  no: "bg-red-50 text-ember",
  warning: "bg-amber-50 text-amber-deep",
  muted: "bg-slate-100 text-slateText",
};

const dotStyles: Partial<Record<keyof typeof variantStyles, string>> = {
  yes: "bg-pine",
  no: "bg-ember",
  warning: "bg-amber",
};

type BadgeProps = {
  children: React.ReactNode;
  variant?: keyof typeof variantStyles;
  className?: string;
};

export function Badge({ children, variant = "neutral", className }: BadgeProps) {
  const dot = dotStyles[variant];
  return (
    <span
      className={cn(
        "inline-flex w-fit items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium leading-4",
        variantStyles[variant],
        className,
      )}
    >
      {dot ? <span aria-hidden="true" className={cn("h-1.5 w-1.5 rounded-full", dot)} /> : null}
      {children}
    </span>
  );
}
