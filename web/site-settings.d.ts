declare const SILUNE_SITE_HOST: string;
declare const SILUNE_SITE_CSS: string;
type HiddenContentRule = { family: string; identity: string };
declare const SILUNE_HIDDEN_SELECTORS: (string | HiddenContentRule)[];
declare const SILUNE_ELEMENT_IDENTITY: (node: Element) => string;
declare const SILUNE_ELEMENT_SHAPES: [selector: string, bounds: [number, number, number, number]][];
