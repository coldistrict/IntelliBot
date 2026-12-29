import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  // Build plain files. The Python backend serves them, so no Node server runs.
  output: "export",
  images: { unoptimized: true },
  reactStrictMode: true,
  devIndicators: false,
};

export default nextConfig;
