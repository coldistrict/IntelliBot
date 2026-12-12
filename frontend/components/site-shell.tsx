"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { ChartColumn, ChartSpline, History, LayoutDashboard, Plus, Settings, ShieldCheck } from "lucide-react";
import { cn } from "@/lib/utils";

const links = [
  { href: "/", label: "Overview", icon: LayoutDashboard },
  { href: "/markets", label: "Markets", icon: ChartSpline },
  { href: "/history", label: "History", icon: History },
  { href: "/scoreboard", label: "Scoreboard", icon: ChartColumn },
];

export function SiteShell({ children }: { children: React.ReactNode }) {
  const pathname = usePathname();
  const active = pathname.startsWith("/analyses") ? "/history" : "/" + (pathname.split("/")[1] ?? "");
  return (
    <div className="flex min-h-screen flex-col">
      <a href="#main" className="sr-only focus:not-sr-only focus:bg-white focus:p-3">Skip to content</a>
      <header className="z-40 border-b border-line bg-white md:sticky md:top-0">
        <div className="mx-auto flex max-w-[1320px] flex-wrap items-center justify-between gap-x-4 px-4 sm:px-6 lg:px-10">
          <Link href="/" className="flex h-16 items-center gap-2.5 text-[17px] font-bold tracking-[-0.04em] sm:text-[19px] md:h-[72px]">
            <svg aria-hidden="true" viewBox="0 0 36 36" className="h-8 w-8 sm:h-9 sm:w-9" fill="none">
              <rect width="36" height="36" rx="10" fill="#245bdf" />
              <path d="M8 25V12l11 6-11 7Zm0-13 19-5v14l-8-3m8-11L19 18m0 0v10" stroke="white" strokeWidth="2.4" strokeLinejoin="round" strokeLinecap="round" />
            </svg>
            Polymarket Copilot
          </Link>
          <nav aria-label="Primary" className="order-last flex h-11 w-full justify-between gap-2 sm:justify-center sm:gap-8 lg:order-none lg:h-[72px] lg:w-auto">
            {links.map(({ href, label, icon: Icon }) => (
              <Link key={href} href={href} aria-current={active === href ? "page" : undefined}
                className={cn("relative flex items-center gap-2 text-[13px] font-medium transition hover:text-brand sm:text-sm",
                  active === href ? "font-semibold text-brand after:absolute after:inset-x-0 after:bottom-[-1px] after:h-[3px] after:rounded-t after:bg-brand" : "text-slateText")}>
                <Icon size={17} className="hidden sm:block" aria-hidden />{label}
              </Link>
            ))}
          </nav>
          <div className="flex items-center gap-2 sm:gap-4">
            <Link href="/settings" title="Settings" aria-label="Settings" aria-current={active === "/settings" ? "page" : undefined}
              className={cn("icon-button", active === "/settings" && "bg-blue-50 text-brand")}>
              <Settings size={20} />
            </Link>
            <span className="hidden h-6 border-l border-line sm:block" />
            <Link href="/manual" aria-label="New analysis" className="primary-action min-h-9 px-2 sm:min-h-10 sm:px-4">
              <Plus size={18} aria-hidden /><span className="hidden min-[375px]:inline">New<span className="hidden sm:inline"> analysis</span></span>
            </Link>
          </div>
        </div>
      </header>
      <main id="main" className="mx-auto w-full max-w-[1320px] flex-1 px-4 pb-12 pt-6 sm:px-6 sm:pt-8 lg:px-10">{children}</main>
      <footer className="mx-auto flex w-full max-w-[1320px] items-center justify-between gap-4 px-4 pb-6 text-xs text-slateText sm:px-6 lg:px-10">
        <span className="flex items-center gap-1.5"><ShieldCheck size={15} />Research only · No orders placed</span>
        <Link href="/settings" className="hover:text-brand">Provider settings</Link>
      </footer>
    </div>
  );
}
