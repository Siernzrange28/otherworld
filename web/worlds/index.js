// The worlds that ship with Otherworld. A world is only fetched when somebody chooses it (or opens the picker).
// Your own go in ~/.config/otherworld/worlds/ and show up here by themselves: see docs/WORLDS.md.

const at = id => new URL(`./${id}.js`, import.meta.url).href;
const w = (id, name, note, group = 'Places') => ({ id, name, note, group, url: at(id) });

export const WORLDS = [
  w('quest', 'Village', 'A hall per computer. Agents walk to the forge, the library or the arena, and wait for you at the gate.'),
  w('space', 'Space station', 'A hub per computer. Agents fly out to work and hover at the airlock when they need you.'),
  w('pond', 'Living pond', 'Creatures with DNA and small brains. They learn, breed and evolve, and your agents\' work is their food.'),
  w('reef', 'Reef', 'Every agent is a fish. The one that needs you hangs nose up.'),
  w('office', 'Pixel office', 'Everybody at a desk. The one that needs you stands up, hand raised.'),
  w('harbor', 'Harbor', 'Every agent is a ship. The lighthouse points at the one that has waited longest.'),
  w('kitchen', 'Kitchen', 'Every agent is an order ticket. The bell rings when one needs you.'),
  w('lanterns', 'Lanterns', 'Paper lanterns on a night river. A finished one lifts off.'),
  w('hive', 'Hive', 'A comb per computer. Finished work fills it with honey.'),
  w('wires', 'Birds on a wire', 'A bird per agent. The one that needs you sings.'),
  w('aurora', 'Aurora', 'Each working agent raises its own curtain of light.'),
  w('outrun', 'Sunset drive', 'Every agent is a car. The one that needs you pulls over, hazards on.'),
  w('booth', 'Booth', 'Every agent is a DJ. Turn the sound on for this one.', 'With music'),
  w('strings', 'Strings', 'Every agent is a string that hums while it works.', 'With music'),
  w('agents', 'The board', 'Everything about every agent, big enough for the far side of the room.', 'Boards'),
  w('departures', 'Departures', 'A split-flap board. An agent that needs you is calling you.', 'Boards'),
  w('metro', 'Metro', 'A line per computer. A train moves on when its agent does.', 'Boards'),
  w('chicago', 'Chicago', 'A landmark per computer, over the lake.', 'Cities'),
  w('newyork', 'New York', 'A landmark per computer, across the river.', 'Cities'),
  w('atlanta', 'Atlanta', 'A landmark per computer, down Peachtree.', 'Cities'),
  w('seattle', 'Seattle', 'A landmark per computer, by the sound.', 'Cities'),
  w('shanghai', 'Shanghai', 'A landmark per computer, over the Huangpu.', 'Cities'),
  w('hongkong', 'Hong Kong', 'A landmark per computer, over the harbour.', 'Cities'),
  w('shenzhen', 'Shenzhen', 'A landmark per computer.', 'Cities'),
  w('guangzhou', 'Guangzhou', 'A landmark per computer, on the Pearl River.', 'Cities'),
  w('tokyo', 'Tokyo', 'A landmark per computer. Watch for the bullet train.', 'Cities'),
  w('london', 'London', 'A landmark per computer, along the Thames.', 'Cities'),
  w('paris', 'Paris', 'A landmark per computer. On the hour the tower sparkles.', 'Cities'),
];
export const FIRST = 'quest';
