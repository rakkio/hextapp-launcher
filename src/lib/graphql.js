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
  'wii-u',
  'switch',
  'ps1',
  'ps2',
  'ps3',
  'psp',
  'mega-drive',
  'dreamcast',
  'mame',
]);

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
    if (rawCat.includes(slug)) {
      return { itemType: 'retro', consoleSlug: slug };
    }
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
  const data = await runGraphql(SEARCH_ITEMS_QUERY, {
    search: search || null,
    limit,
    page,
    platform: platform || null,
    categorySlug: categorySlug || null,
    includeChildren,
    sortBy: sortBy || null,
  });

  const rawItems = data?.items?.items || [];
  const pagination = data?.items?.pagination || {
    page,
    limit,
    totalPages: 1,
    totalCount: rawItems.length,
    hasNextPage: false,
  };

  const allowApple = platform && ['MACOS', 'MAC', 'IOS'].includes(String(platform).toUpperCase());
  const visibleItems = allowApple ? rawItems : rawItems.filter((it) => !isApplePlatformItem(it));

  return {
    pagination,
    items: visibleItems.map((it) => ({
      ...it,
      coverImage: it.steam?.header || it.steam?.capsule || it.logo?.url || null,
      heroImage: it.steam?.hero || it.steam?.header || it.logo?.url || null,
      fileSize: it.currentSize || null,
      downloadUrl: it.currentDownloadUrl || it.downloadUrl || null,
    })),
  };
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

export async function resolveItemDownloadUrl(item) {
  if (item.downloadUrl) return item.downloadUrl;
  const data = await runGraphql(ITEM_DETAIL_QUERY, { slug: item.slug });
  const detail = data?.item;
  if (!detail) return null;
  const activeVer = detail.versions?.find((v) => v.isActive) || detail.versions?.[0];
  return (
    detail.currentDownloadUrl ||
    detail.downloadUrl ||
    activeVer?.downloadLinks?.primary?.url ||
    `https://api.hextapp.com/api/download/${item.id}`
  );
}
