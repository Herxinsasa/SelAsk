/**
 * @brief Whitelisted Lucide inline SVG icon mapper (zero Unicode Emoji for Win10/11 consistency).
 */

import {
  AlignLeft,
  Bookmark,
  BookOpen,
  Code2,
  FileText,
  Globe,
  Languages,
  MessageSquare,
  Save,
  Search,
  Sparkles,
  Wand2,
  type LucideIcon,
} from "lucide-react";

const ICON_MAP: Record<string, LucideIcon> = {
  search: Search,
  languages: Languages,
  sparkles: Sparkles,
  "align-left": AlignLeft,
  save: Save,
  globe: Globe,
  "wand-2": Wand2,
  "book-open": BookOpen,
  "code-2": Code2,
  bookmark: Bookmark,
  "message-square": MessageSquare,
  "file-text": FileText,
};

interface ActionIconProps {
  name: string;
  size?: number;
  strokeWidth?: number;
  className?: string;
}

/** @brief Render a whitelisted Lucide icon by name, falling back to `Sparkles`. */
export function ActionIcon({
  name,
  size = 15,
  strokeWidth = 1.8,
  className,
}: ActionIconProps) {
  const Icon = ICON_MAP[name] ?? Sparkles;
  return <Icon size={size} strokeWidth={strokeWidth} className={className} aria-hidden="true" />;
}
