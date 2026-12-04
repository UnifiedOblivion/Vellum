import type { Connector, MailAccount, MailSecurity } from "./api";

export interface MailPreset {
  id: MailAccount["preset"];
  name: string;
  blurb: string;
  imapHost: string;
  imapPort: number;
  imapSecurity: MailSecurity;
  smtpHost: string;
  smtpPort: number;
  smtpSecurity: MailSecurity;
  emailPlaceholder: string;
  passwordLabel: string;
  passwordHint: string;
  help: string;
  helpUrl?: string;
  helpLink?: string;
}

// Built-in IMAP/SMTP presets verified against official provider documentation (2026-12-04).
export const mailPresets: MailPreset[] = [
  {
    id: "gmail",
    name: "Gmail",
    blurb: "Read, search, and send Gmail with a Google app password.",
    imapHost: "imap.gmail.com",
    imapPort: 993,
    imapSecurity: "tls",
    smtpHost: "smtp.gmail.com",
    smtpPort: 465,
    smtpSecurity: "tls",
    emailPlaceholder: "you@gmail.com",
    passwordLabel: "App password",
    passwordHint: "16-character Google app password",
    help: "Requires 2-Step Verification on your Google Account. Generate a 16-character app password and paste it here (spaces are ignored).",
    helpUrl: "https://myaccount.google.com/apppasswords",
    helpLink: "Create app password",
  },
  {
    id: "proton",
    name: "Proton Mail",
    blurb: "Connect through Proton Mail Bridge running on this PC.",
    imapHost: "127.0.0.1",
    imapPort: 1143,
    imapSecurity: "starttls",
    smtpHost: "127.0.0.1",
    smtpPort: 1025,
    smtpSecurity: "starttls",
    emailPlaceholder: "you@proton.me",
    passwordLabel: "Bridge password",
    passwordHint: "Password from Proton Mail Bridge",
    help: "Requires a paid Proton plan with Proton Mail Bridge running on this PC. Use the password from Bridge's Mailbox details, not your Proton account password.",
    helpUrl: "https://proton.me/mail/bridge",
    helpLink: "Proton Mail Bridge",
  },
  {
    id: "hostinger",
    name: "Hostinger Mail",
    blurb: "Connect a Hostinger mailbox over IMAP and SMTP.",
    imapHost: "imap.hostinger.com",
    imapPort: 993,
    imapSecurity: "tls",
    smtpHost: "smtp.hostinger.com",
    smtpPort: 465,
    smtpSecurity: "tls",
    emailPlaceholder: "you@yourdomain.com",
    passwordLabel: "Mailbox password",
    passwordHint: "Hostinger mailbox password",
    help: "Sign in with your full Hostinger email address and mailbox password.",
  },
  {
    id: "custom",
    name: "Other (IMAP/SMTP)",
    blurb: "Any mailbox with standard IMAP and SMTP servers.",
    imapHost: "",
    imapPort: 993,
    imapSecurity: "tls",
    smtpHost: "",
    smtpPort: 465,
    smtpSecurity: "tls",
    emailPlaceholder: "you@example.com",
    passwordLabel: "Password",
    passwordHint: "Mailbox or app password",
    help: "Enter your provider's IMAP and SMTP server details. TLS uses implicit SSL/TLS (993/465); STARTTLS upgrades a plain connection (143/587).",
  },
];

export const mailPreset = (id: MailAccount["preset"]) => mailPresets.find((p) => p.id === id) ?? mailPresets[3];

export interface GalleryItem {
  id: string;
  name: string;
  blurb: string;
  url: string;
  auth: Connector["auth"];
  /** Where to make a token, for token servers. */
  tokenUrl?: string;
  tokenHint?: string;
}

// Remote MCP servers that let a new app sign in by itself (OAuth dynamic client registration or a
// client metadata document) or need no sign-in at all. Probed 2026-11-25: docs/assistant/mcp/probe.json.
// Servers that only accept pre-registered apps (Slack, Asana, Zoom, HubSpot, Box, Spotify) and
// Google's (which need a Google-approved client) are left out until they open up.
export const gallery: GalleryItem[] = [
  { id: "notion", name: "Notion", blurb: "Search, read, and update pages and databases.", url: "https://mcp.notion.com/mcp", auth: "oauth" },
  { id: "linear", name: "Linear", blurb: "Find, create, and update issues and projects.", url: "https://mcp.linear.app/mcp", auth: "oauth" },
  { id: "todoist", name: "Todoist", blurb: "Add tasks, check today's list, and mark items complete.", url: "https://ai.todoist.net/mcp", auth: "oauth" },
  { id: "atlassian", name: "Jira & Confluence", blurb: "Search and update Jira issues, sprints, and Confluence pages.", url: "https://mcp.atlassian.com/v2/mcp", auth: "oauth" },
  {
    id: "github",
    name: "GitHub",
    blurb: "Browse repositories, issues, pull requests, and code.",
    url: "https://api.githubcopilot.com/mcp/",
    auth: "token",
    tokenUrl: "https://github.com/settings/personal-access-tokens/new",
    tokenHint: "Fine-grained personal access token",
  },
  { id: "granola", name: "Granola", blurb: "Search and ask about your meeting notes.", url: "https://mcp.granola.ai/mcp", auth: "oauth" },
  { id: "clickup", name: "ClickUp", blurb: "Access tasks, docs, and lists.", url: "https://mcp.clickup.com/mcp", auth: "oauth" },
  { id: "trello", name: "Trello", blurb: "View and manage boards, lists, and cards.", url: "https://mcp.trello.com/v1", auth: "oauth" },
  { id: "monday", name: "monday.com", blurb: "Access boards, items, and updates.", url: "https://mcp.monday.com/mcp", auth: "oauth" },
  { id: "airtable", name: "Airtable", blurb: "Read and update bases and records.", url: "https://mcp.airtable.com/mcp", auth: "oauth" },
  { id: "dropbox", name: "Dropbox", blurb: "Search and read files in Dropbox.", url: "https://mcp.dropbox.com/claude_app_mcp", auth: "oauth" },
  { id: "figma", name: "Figma", blurb: "Read designs, components, and comments.", url: "https://mcp.figma.com/mcp", auth: "oauth" },
  { id: "canva", name: "Canva", blurb: "Find and create designs.", url: "https://mcp.canva.com/mcp", auth: "oauth" },
  { id: "miro", name: "Miro", blurb: "Read boards and add content.", url: "https://mcp.miro.com/", auth: "oauth" },
  { id: "sentry", name: "Sentry", blurb: "Inspect errors, issues, and releases.", url: "https://mcp.sentry.dev/mcp", auth: "oauth" },
  { id: "vercel", name: "Vercel", blurb: "Check projects, deployments, and logs.", url: "https://mcp.vercel.com/", auth: "oauth" },
  { id: "cloudflare", name: "Cloudflare", blurb: "Manage Workers, KV, R2, and D1.", url: "https://bindings.mcp.cloudflare.com/mcp", auth: "oauth" },
  { id: "supabase", name: "Supabase", blurb: "Inspect projects, tables, and SQL queries.", url: "https://mcp.supabase.com/mcp", auth: "oauth" },
  { id: "stripe", name: "Stripe", blurb: "Look up customers, payments, and invoices.", url: "https://mcp.stripe.com/", auth: "oauth" },
  { id: "zapier", name: "Zapier", blurb: "Run automated actions across connected apps.", url: "https://mcp.zapier.com/api/v1/connect", auth: "oauth" },
  { id: "strava", name: "Strava", blurb: "Check your activities and stats.", url: "https://mcp.strava.com/mcp", auth: "oauth" },
  { id: "microsoft-learn", name: "Microsoft Learn", blurb: "Search Microsoft documentation.", url: "https://learn.microsoft.com/api/mcp", auth: "none" },
  { id: "context7", name: "Context7", blurb: "Look up current documentation for code libraries.", url: "https://mcp.context7.com/mcp", auth: "none" },
];

export const monogram = (name: string) =>
  name
    .replace(/[^A-Za-z0-9 &.]/g, "")
    .split(/[\s&.]+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => w[0])
    .join("")
    .toUpperCase();

export const slug = (name: string) =>
  name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "")
    .slice(0, 24) || "server";
