import * as orchard from './adapters/orchard.js';
import * as boreal from './adapters/boreal.js';
import * as cedar from './adapters/cedar.js';
import * as delta from './adapters/delta.js';
import * as elm from './adapters/elm.js';
import * as fjord from './adapters/fjord.js';
import * as grove from './adapters/grove.js';
import * as harbor from './adapters/harbor.js';
import * as iris from './adapters/iris.js';
import * as juniper from './adapters/juniper.js';

const vendors = { orchard, boreal, cedar, delta, elm, fjord, grove, harbor, iris, juniper };
export function convert(vendor, input) {
  if (!Object.hasOwn(vendors, vendor)) throw new Error(`unknown vendor: ${vendor}`);
  return vendors[vendor].adapt(input);
}
