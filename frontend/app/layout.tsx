import type { Metadata } from "next";
import { SiteShell } from "@/components/site-shell";
import "@fontsource-variable/inter";
import "./globals.css";

export const metadata: Metadata = {
  title: { default: "Polymarket Copilot", template: "%s · Polymarket Copilot" },
  description: "Explore Polymarket prices, research claims and measure forecast accuracy.",
};

export default function RootLayout({ children }: Readonly<{ children: React.ReactNode }>) {
  return (
    <html lang="en" data-scroll-behavior="smooth">
      <body className="bg-canvas font-sans text-ink antialiased">
        <SiteShell>{children}</SiteShell>
      </body>
    </html>
  );
}
