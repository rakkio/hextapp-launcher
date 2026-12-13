import { invokeCmd } from './tauriBridge.js';

const GRAPHQL_URL = import.meta.env.DEV ? '/graphql' : 'https://api.hextapp.com/graphql';

const SEARCH_ITEMS_QUERY = `
  query LauncherCatalog(
    $search: String
    $limit: Int
    $page: Int
    $platform: String
    $categorySlug: String
    $includeChildren: Boolean
    $sortBy: ItemSortBy
  ) {
    items(
      search: $search
      limit: $limit
      page: $page
      platform: $platform
      categorySlug: $categorySlug
      includeChildren: $includeChildren
      sortBy: $sortBy
    ) {
      pagination {
        page
        limit
        totalPages
        totalCount
        hasNextPage
      }
      items {
        id
        name
        slug
        description
        shortDescription
        contentType
        platform
        currentVersion
        currentSize
        publisher
        releaseDate
        lastUpdated
        genres
        tags
        currentDownloadUrl
        downloadUrl
        downloads
        rating
        reviewsCount
        viewCount
        logo {
          url
          alt
        }
        images {
          url
          alt
          order
        }
        steam {
          header
          hero
          capsule
        }
        developer {
          name
        }
        systemRequirements {
          minimum
          recommended
        }
        retro {
          region
          serial
          romCount
          emulates
          verified
          format
        }
        category {
          id
          name
          slug
        }
        securityVerification {
          verified
          sha256
          virustotalUrl
          scanner
          scannedFile
          malicious
          realMalwareHits
          verdict
          checkedAt
        }
      }
    }
  }
`;

const CATEGORIES_QUERY = `
  query LauncherCategories {
    categories(isActive: true) {
      id
      name
      slug
      platform
      metadata {
        totalItems
      }
    }
  }
`;

const ITEM_DETAIL_QUERY = `
  query LauncherItemDetail($slug: String) {
    item(slug: $slug) {
      id
      currentDownloadUrl
      downloadUrl
      securityVerification {
        verified
        sha256
        virustotalUrl
        scanner
        scannedFile
        malicious
        realMalwareHits
        verdict
        checkedAt
      }
      versions {
        version
        size
        releaseDate
        changelog
        isActive
        downloadLinks {
          primary {
            url
            isActive
          }
        }
      }
    }
  }
`;

const RETRO_SLUGS = new Set([
  'snes',
  'nes',
  'game-boy',
  'gba',
  'n64',
  'nds',
  '3ds',
  'gamecube-wii',
  'gamecube',
  'wii',
  'wii-u',
  'switch',
  'ps1',
  'ps2',
  'ps3',
  'psp',
  'ps-vita',
  'xbox',
  'xbox360',
  'mega-drive',
  'dreamcast',
  'saturn',
  'mame',
  'atari',
]);

const RETRO_PLATFORM_MAP = {
  SNES: 'snes',
  NES: 'nes',
  GAMEBOY: 'game-boy',
  GBA: 'gba',
  N64: 'n64',
  NDS: 'nds',
  '3DS': '3ds',
  GAMECUBE: 'gamecube-wii',
  WII: 'gamecube-wii',
  WIIU: 'wii-u',
  'WII-U': 'wii-u',
  SWITCH: 'switch',
  PS1: 'ps1',
  PS2: 'ps2',
  PS3: 'ps3',
  PSP: 'psp',
  PSVITA: 'ps-vita',
  'PS-VITA': 'ps-vita',
  XBOX: 'xbox',
  XBOX360: 'xbox360',
  MEGADRIVE: 'mega-drive',
  GENESIS: 'mega-drive',
  DREAMCAST: 'dreamcast',
  SATURN: 'saturn',
  ARCADE: 'mame',
  MAME: 'mame',
  ATARI: 'atari',
};

async function runGraphql(query, variables = {}) {
  let json;
  if (typeof window !== 'undefined' && window.__TAURI_INTERNALS__) {
    json = await invokeCmd('graphql_query', { query, variables });
  } else {
    const res = await fetch(GRAPHQL_URL, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ query, variables }),
    });
    if (!res.ok) throw new Error(`GraphQL HTTP ${res.status}`);
    json = await res.json();
  }
  if (json.errors?.length) {
    throw new Error(json.errors[0].message);
  }
  return json.data;
}

export function isApplePlatformItem(item) {
  const platform = (item?.platform || '').toUpperCase();
  const contentType = (item?.contentType || '').toLowerCase();
  const rawSlug = (item?.slug || '').toLowerCase();
  const rawCat = (item?.category?.slug || '').toLowerCase();
  const dlUrl = (item?.currentDownloadUrl || item?.downloadUrl || '').toLowerCase();
  return (
    platform === 'MACOS' ||
    platform === 'MAC' ||
    platform === 'IOS' ||
    contentType === 'ipa' ||
    contentType === 'dmg' ||
    rawSlug.includes('-macos') ||
    rawSlug.includes('-ios') ||
    rawCat.includes('macos') ||
    rawCat === 'ios' ||
    dlUrl.endsWith('.dmg') ||
    dlUrl.endsWith('.ipa')
  );
}

export function inferItemKind(item) {
  const rawCat = (item?.category?.slug || '').toLowerCase();
  const normalizedCat = rawCat.replace(/-retro$/, '');
  const platform = (item?.platform || '').toUpperCase();
  const contentType = (item?.contentType || '').toLowerCase();
  const rawSlug = (item?.slug || '').toLowerCase();

  if (RETRO_SLUGS.has(normalizedCat)) {
    return { itemType: 'retro', consoleSlug: normalizedCat };
  }
  if (RETRO_PLATFORM_MAP[platform]) {
    return { itemType: 'retro', consoleSlug: RETRO_PLATFORM_MAP[platform] };
  }
  if (isApplePlatformItem(item)) {
    const isIos = platform === 'IOS' || contentType === 'ipa' || rawSlug.includes('-ios');
    return { itemType: isIos ? 'ios' : 'macos', consoleSlug: null };
  }
  if (
    platform === 'ANDROID' ||
    contentType === 'apk' ||
    rawCat.includes('android') ||
    rawSlug.includes('-android')
  ) {
    return { itemType: 'android', consoleSlug: null };
  }
  for (const slug of RETRO_SLUGS) {
    if (rawCat.includes(slug) || rawSlug.includes(`-${slug}`)) {
      return { itemType: 'retro', consoleSlug: slug };
    }
  }
  if (
    contentType === 'iso' ||
    contentType === 'rom' ||
    platform === 'CROSS-PLATFORM' ||
    platform === 'CROSS_PLATFORM' ||
    rawCat.includes('retro')
  ) {
    return { itemType: 'retro', consoleSlug: normalizedCat || 'retro' };
  }
  return { itemType: 'pc', consoleSlug: null };
}

export async function fetchCategories() {
  const data = await runGraphql(CATEGORIES_QUERY);
  const cats = data?.categories || [];
  return cats
    .filter((c) => (c.metadata?.totalItems || 0) > 0)
    .sort((a, b) => (b.metadata?.totalItems || 0) - (a.metadata?.totalItems || 0));
}

export async function fetchCatalog({
  search = '',
  limit = 25,
  page = 1,
  platform = null,
  categorySlug = null,
  includeChildren = true,
  sortBy = null,
} = {}) {
  const allowApple = platform && ['MACOS', 'MAC', 'IOS'].includes(String(platform).toUpperCase());
  const needsClientAppleFilter = !platform && !allowApple;

  // When filtering out iOS/macOS client-side on an unfiltered "All platforms" query,
  // over-fetch and paginate (up to 5 pages) so we still return a full `limit` of items.
  const requestLimit = needsClientAppleFilter ? Math.min(100, Math.max(limit * 4, 50)) : limit;
  const maxExtraPages = needsClientAppleFilter ? 5 : 1;

  let collected = [];
  let pagination = null;

  for (let offset = 0; offset < maxExtraPages; offset += 1) {
    const currentPage = needsClientAppleFilter ? (page - 1) * maxExtraPages + 1 + offset : page;
    const data = await runGraphql(SEARCH_ITEMS_QUERY, {
      search: search || null,
      limit: requestLimit,
      page: currentPage,
      platform: platform || null,
      categorySlug: categorySlug || null,
      includeChildren,
      sortBy: sortBy || null,
    });

    const rawItems = data?.items?.items || [];
    if (!pagination && data?.items?.pagination) {
      pagination = data.items.pagination;
    }

    const filtered = allowApple ? rawItems : rawItems.filter((it) => !isApplePlatformItem(it));
    collected = collected.concat(filtered);

    const hasNext = Boolean(data?.items?.pagination?.hasNextPage);
    if (!needsClientAppleFilter || collected.length >= limit || !hasNext || rawItems.length === 0) {
      break;
    }
  }

  const visibleItems = collected.slice(0, limit);
  const resolvedPagination = pagination || {
    page,
    limit,
    totalPages: 1,
    totalCount: visibleItems.length,
    hasNextPage: false,
  };

  return {
    pagination: { ...resolvedPagination, page, limit },
    items: visibleItems.map((it) => ({
      ...it,
      coverImage: it.steam?.header || it.steam?.capsule || it.logo?.url || null,
      heroImage: it.steam?.hero || it.steam?.header || it.logo?.url || null,
      fileSize: it.currentSize || null,
      downloadUrl: it.currentDownloadUrl || it.downloadUrl || null,
    })),
  };
}

const ITEM_BY_SLUG_OR_ID_QUERY = `
  query LauncherItemBySlugOrId($id: ID, $slug: String) {
    item(id: $id, slug: $slug) {
      id
      name
      slug
      description
      shortDescription
      contentType
      platform
      currentVersion
      currentSize
      downloads
      rating
      currentDownloadUrl
      downloadUrl
      logo {
        url
        alt
      }
      images {
        url
        alt
      }
      category {
        id
        name
        slug
      }
    }
  }
`;

export async function fetchItemBySlugOrId(slugOrId) {
  const key = String(slugOrId || '').trim();
  if (!key) return null;
  const isObjectId = /^[0-9a-fA-F]{24}$/.test(key);
  try {
    const data = await runGraphql(
      ITEM_BY_SLUG_OR_ID_QUERY,
      isObjectId ? { id: key } : { slug: key }
    );
    const it = data?.item;
    if (!it) return null;
    return {
      ...it,
      coverImage: it.logo?.url || it.images?.[0]?.url || null,
      downloadUrl: it.currentDownloadUrl || it.downloadUrl || null,
    };
  } catch {
    return null;
  }
}

export async function fetchItemReleases(slug) {
  if (!slug) return [];
  try {
    const data = await runGraphql(ITEM_DETAIL_QUERY, { slug });
    return data?.item?.versions || [];
  } catch {
    return [];
  }
}

export async function resolveItemDownloadUrls(item) {
  const candidates = [];
  const addUrl = (u) => {
    if (typeof u !== 'string') return;
    const trimmed = u.trim();
    if (!trimmed || candidates.includes(trimmed)) return;
    candidates.push(trimmed);
  };

  addUrl(item.downloadUrl);
  if (item.slug) {
    try {
      const data = await runGraphql(ITEM_DETAIL_QUERY, { slug: item.slug });
      const detail = data?.item;
      if (detail) {
        const activeVer = detail.versions?.find((v) => v.isActive) || detail.versions?.[0];
        addUrl(detail.currentDownloadUrl);
        addUrl(detail.downloadUrl);
        addUrl(activeVer?.downloadLinks?.primary?.url);
        for (const m of activeVer?.downloadLinks?.mirrors || []) {
          addUrl(m?.url);
        }
      }
    } catch {
      /* fallback to item.id endpoint below */
    }
  }
  if (item.id) {
    addUrl(`https://api.hextapp.com/api/download/${item.id}`);
  }

  // Prefer direct HTTP hosts (B2, VPS, Pixeldrain, FileDitch) before web/CF-gated hosts (GoFile, MediaFire, Buzzheavier)
  const webHostRe = /gofile\.io\/d\/|mediafire\.com\/|buzzheavier\.com\/|bzzhr\.co\//i;
  const direct = candidates.filter((u) => !webHostRe.test(u));
  const webHosts = candidates.filter((u) => webHostRe.test(u));
  return [...direct, ...webHosts];
}

export async function resolveItemDownloadUrl(item) {
  const urls = await resolveItemDownloadUrls(item);
  return urls[0] || null;
}
